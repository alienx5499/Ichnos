// Copyright (c) 2026, Prabal Patra. All rights reserved.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Priority inversion: a waiter is blocked on a mutex while
//!
//! 1. its owner is Ready (runnable, but not running),
//! 2. every CPU the owner has run on so far is taken by a thread above the
//!    owner's priority (a free, idle or lower CPU means the owner is only
//!    waiting to be dispatched), and
//! 3. a third thread, the medium, runs on any CPU with
//!    `owner priority < medium priority < waiter priority`.
//!
//! - The inequalities are strict: a medium tied with the waiter would share
//!   the CPU with it anyway, and one tied with the owner does not displace it
//!   by priority, so neither tie is an inversion.
//! - Any CPU counts for the medium because CPU affinity (runmask) is not in
//!   the trace; the reported CPU is the one the named medium ran on. For the
//!   owner, the CPUs it was seen on stand in for its runmask: a workload
//!   pinned to one CPU next to an idle one is still inverted.
//! - Every open run is cut at each thread state event, and each slice is
//!   judged against the owner's state, CPU and priority and the waiter's
//!   priority as they held during it, so a change mid-run splits the run.
//!
//! All slices that invert one wait form one episode, from the first slice's
//! start to the last's end.

use crate::episode::{Episode, OwnerNow};
use crate::fast_map::FastMap;
use crate::runs::{cpu_bit, CpuSet, OpenRuns};
use crate::sync::Change;
pub use crate::timeline::ThreadPrio;
use crate::timeline::{ThreadKey, Timeline, Transition};
use ichnos_kev::ThreadState;
use serde::{Deserialize, Serialize};
use std::hash::Hash;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inversion {
    /// Address of the mutex in the owner's process.
    pub sync_p: u64,
    /// The mutex's owner at the priority it had when the waiter called lock
    /// or the mutex passed to it.
    pub owner: ThreadPrio,
    /// While `owner` was itself blocked on a mutex, the end of that chain of
    /// waits at its priority in the first slice: the thread the wait
    /// depended on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain_end: Option<ThreadPrio>,
    pub waiter: ThreadPrio,
    /// The in-between thread that ran longest during the episode.
    pub medium: ThreadPrio,
    pub start_ns: u64,
    pub duration_ns: u64,
    /// The CPU the named medium thread ran on.
    pub cpu: u8,
    /// Run time of all medium threads in the episode; above `duration_ns`
    /// when mediums ran on several CPUs at once.
    #[serde(default)]
    pub medium_ns: u64,
}

impl Inversion {
    /// The thread the wait depended on: the end of the chain, else the owner.
    pub fn blocker(&self) -> ThreadPrio {
        self.chain_end.unwrap_or(self.owner)
    }
}

/// The owner ran at (at least) the waiter's priority while the waiter was
/// blocked: priority inheritance at work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Boost {
    pub sync_p: u64,
    /// The owner at its raised priority.
    pub owner: ThreadPrio,
    pub from_priority: u32,
    pub waiter: ThreadPrio,
    pub time_ns: u64,
}

#[derive(Debug, Default)]
pub struct InversionFinder {
    min_duration_ns: u64,
    runs: OpenRuns,
    episodes: FastMap<ThreadKey, Episode>,
    /// The waiters of the open episodes, by owner.
    by_owner: FastMap<ThreadKey, Vec<ThreadKey>>,
    /// The waiters of the open episodes, by waiter pid and mutex.
    by_mutex: FastMap<(u32, u64), Vec<ThreadKey>>,
    /// The CPUs each thread has run on so far.
    cpus: FastMap<ThreadKey, CpuSet>,
    /// Reused per event: the priority running on each CPU, and what each
    /// open wait depends on, in `episodes` order.
    running: Vec<Option<u32>>,
    owners: Vec<OwnerNow>,
    found: Vec<Inversion>,
    boosts: Vec<Boost>,
}

impl InversionFinder {
    pub fn new(min_duration_ns: u64) -> Self {
        Self {
            min_duration_ns,
            ..Self::default()
        }
    }

    /// Feeds a transition already applied to `timeline` and `change` from
    /// the sync model for the same event.
    pub fn on_transition(&mut self, t: &Transition, change: &Change, timeline: &Timeline) {
        // judge what ran up to now against the state that held until now
        self.credit_open_runs(t.time_ns);
        self.runs.on_transition(t);
        if let Some((wait, _)) = change.ended {
            self.finish_episode(wait.waiter);
            // a mutex waiter that wakes now owns the mutex; shortcut: a lock
            // that timed out looks the same, needs the lock call's exit value
            let woke = matches!(t.to, ThreadState::Ready | ThreadState::Running);
            if let Some(sync_p) = wait.sync_p.filter(|_| woke) {
                let same = self.by_mutex.get(&(t.key.pid, sync_p));
                for waiter in same.into_iter().flatten() {
                    let Some(e) = self.episodes.get_mut(waiter) else {
                        continue;
                    };
                    unindex(&mut self.by_owner, e.owner, *waiter);
                    e.hand_off(t.key, timeline);
                    self.by_owner.entry(t.key).or_default().push(*waiter);
                }
            }
        }
        if t.to == ThreadState::Running {
            *self.cpus.entry(t.key).or_default() |= cpu_bit(t.cpu);
        }
        if !self.episodes.is_empty() {
            self.observe(t);
        }
        if let Some(wait) = change.began {
            if let Some(episode) = Episode::new(&wait, timeline) {
                self.remove_episode(wait.waiter);
                self.by_owner
                    .entry(episode.owner)
                    .or_default()
                    .push(wait.waiter);
                self.by_mutex
                    .entry((wait.waiter.pid, episode.sync_p))
                    .or_default()
                    .push(wait.waiter);
                self.episodes.insert(wait.waiter, episode);
            }
            // inheritance can raise the owner between the lock call and blocking
            if let Some(owner) = wait.owner {
                self.note_boost(owner, timeline.priority(owner), t.time_ns);
            }
        }
        self.note_boost(t.key, t.priority, t.time_ns);
    }

    /// Closes the episodes still open at the end of the trace.
    pub fn finish(mut self, end_ns: u64) -> (Vec<Inversion>, Vec<Boost>) {
        self.credit_open_runs(end_ns);
        let mut waiters: Vec<ThreadKey> = self.episodes.keys().copied().collect();
        waiters.sort();
        for waiter in waiters {
            self.finish_episode(waiter);
        }
        self.found
            .sort_by_key(|i| (i.start_ns, i.waiter.pid, i.waiter.tid));
        self.boosts
            .sort_by_key(|b| (b.time_ns, b.waiter.pid, b.waiter.tid));
        (self.found, self.boosts)
    }

    /// Passes `t` to the episodes its thread waits in or owns, the only
    /// ones it can change.
    fn observe(&mut self, t: &Transition) {
        if let Some(e) = self.episodes.get_mut(&t.key) {
            e.observe(t);
        }
        for waiter in self.by_owner.get(&t.key).into_iter().flatten() {
            if let Some(e) = self.episodes.get_mut(waiter).filter(|_| *waiter != t.key) {
                e.observe(t);
            }
        }
    }

    fn remove_episode(&mut self, waiter: ThreadKey) -> Option<Episode> {
        let episode = self.episodes.remove(&waiter)?;
        unindex(&mut self.by_owner, episode.owner, waiter);
        unindex(&mut self.by_mutex, (waiter.pid, episode.sync_p), waiter);
        Some(episode)
    }

    fn finish_episode(&mut self, waiter: ThreadKey) {
        let episode = self.remove_episode(waiter);
        if let Some(found) = episode.and_then(|e| e.into_inversion(self.min_duration_ns)) {
            self.found.push(found);
        }
    }

    /// Credits every run's unjudged part up to `now_ns` to the episodes it
    /// inverts, then restarts it at `now_ns`.
    fn credit_open_runs(&mut self, now_ns: u64) {
        // most events come with no wait open: then only the starts move
        self.owners.clear();
        if !self.episodes.is_empty() {
            self.running.clear();
            self.running.extend(self.runs.priorities());
            let (episodes, cpus, running) = (&self.episodes, &self.cpus, &self.running);
            self.owners.extend(episodes.values().map(|e| {
                let end = chain_end(episodes, e);
                let owner_cpus = cpus.get(&end.owner).copied().unwrap_or(0);
                end.current_owner(owner_cpus, running)
            }));
        }
        // no owner kept off a CPU means no run can invert anything: only cut
        if !self.owners.iter().any(OwnerNow::is_kept_off) {
            self.runs.cut(now_ns);
            return;
        }
        let slices = self.runs.cut(now_ns);
        // `episodes` is unchanged since `owners` was built, so its order still pairs
        // each episode with its owner; only a kept-off owner lets a slice invert
        let pairs = self.episodes.values_mut().zip(&self.owners);
        for (e, owner) in pairs.filter(|(_, o)| o.is_kept_off()) {
            for p in slices {
                if e.inverted_by(p.key, p.priority, owner) {
                    e.credit(p.key, p.priority, p.cpu, (p.start_ns, p.end_ns), owner);
                }
            }
        }
    }

    /// Records a boost the first time an episode's owner shows `priority` at
    /// or above its waiter's.
    fn note_boost(&mut self, key: ThreadKey, priority: Option<u32>, time_ns: u64) {
        let Some(priority) = priority.filter(|_| !self.episodes.is_empty()) else {
            return;
        };
        let Some(waiters) = self.by_owner.get(&key) else {
            return;
        };
        for waiter in waiters {
            let Some(e) = self.episodes.get_mut(waiter) else {
                continue;
            };
            if e.raised_to(key, priority) {
                e.boosted = true;
                self.boosts.push(Boost {
                    sync_p: e.sync_p,
                    owner: key.at(priority),
                    from_priority: e.owner_priority,
                    waiter: e.waiter,
                    time_ns,
                });
            }
        }
    }
}

/// Drops `waiter` from the waiters under `key`.
fn unindex<K: Hash + Eq>(index: &mut FastMap<K, Vec<ThreadKey>>, key: K, waiter: ThreadKey) {
    if let Some(waiters) = index.get_mut(&key) {
        waiters.retain(|w| *w != waiter);
        if waiters.is_empty() {
            index.remove(&key);
        }
    }
}

/// How many owners blocked on further mutexes are followed.
const MAX_CHAIN: usize = 8;

/// The episode whose owner `e`'s wait depends on: `e` itself, or, while its
/// owner is blocked on another mutex, the last episode of that chain.
fn chain_end<'a>(episodes: &'a FastMap<ThreadKey, Episode>, mut e: &'a Episode) -> &'a Episode {
    // an owner with an open episode is blocked; the cap also ends a cycle
    // (a deadlock), on a blocked owner, so it is never an inversion
    for _ in 0..MAX_CHAIN {
        match episodes.get(&e.owner) {
            Some(next) => e = next,
            None => break,
        }
    }
    e
}

#[cfg(test)]
#[path = "inversion_tests.rs"]
mod tests;
