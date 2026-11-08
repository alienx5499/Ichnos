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
//! - Every open run is cut at each thread state event, and each piece is
//!   judged against the owner's state, CPU and priority and the waiter's
//!   priority as they held during it, so a change mid-run splits the run.
//!
//! Each piece that inverts a wait is a slice; all slices within one wait form
//! one episode, from the first slice's start to the last's end.

use crate::episode::{cpu_bit, CpuSet, Episode, Holder};
use crate::sync::Change;
use crate::timeline::{ThreadKey, Timeline, Transition};
use ichnos_kev::ThreadState;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A thread with the priority it had in a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadPrio {
    pub pid: u32,
    pub tid: u32,
    pub priority: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inversion {
    /// Address of the mutex in the owner's process.
    pub sync_p: u64,
    /// The thread the wait depended on: the owner at the priority it had
    /// when the waiter called lock or the mutex passed to it, or, while the
    /// owner was itself blocked on a mutex, the end of that chain of waits
    /// at its priority in the first slice.
    pub owner: ThreadPrio,
    /// The mutex's own owner, when `owner` is the end of a chain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<ThreadPrio>,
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

/// The part of a thread's run on one CPU not yet judged.
#[derive(Debug, Clone, Copy)]
struct Segment {
    key: ThreadKey,
    priority: Option<u32>,
    start_ns: u64,
}

#[derive(Debug, Default)]
pub struct InversionFinder {
    min_duration_ns: u64,
    segments: Vec<Option<Segment>>,
    episodes: HashMap<ThreadKey, Episode>,
    /// The CPUs each thread has run on so far.
    cpus: HashMap<ThreadKey, CpuSet>,
    /// Reused per event: the priority running on each CPU, and what each
    /// open wait depends on.
    running: Vec<Option<u32>>,
    holders: Vec<(ThreadKey, Holder)>,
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
        for seg in &mut self.segments {
            if seg.is_some_and(|s| s.key == t.key) {
                *seg = None;
            }
        }
        if let Some((block, _)) = change.ended {
            self.finish_episode(block.waiter);
            // a mutex waiter that wakes now owns the mutex; shortcut: a lock
            // that timed out looks the same, needs the lock call's exit value
            let woke = matches!(t.to, ThreadState::Ready | ThreadState::Running);
            if let Some(sync_p) = block.sync_p.filter(|_| woke) {
                let same = |e: &Episode| e.sync_p == sync_p && e.waiter.pid == t.key.pid;
                for e in self.episodes.values_mut().filter(|e| same(e)) {
                    e.hand_off(t.key, timeline);
                }
            }
        }
        if t.to == ThreadState::Running {
            let cpu = usize::from(t.cpu);
            if self.segments.len() <= cpu {
                self.segments.resize(cpu + 1, None);
            }
            self.segments[cpu] = Some(Segment {
                key: t.key,
                priority: t.priority,
                start_ns: t.time_ns,
            });
            *self.cpus.entry(t.key).or_default() |= cpu_bit(t.cpu);
        }
        for e in self.episodes.values_mut() {
            e.observe(t);
        }
        if let Some(block) = change.began {
            if let Some(episode) = Episode::new(&block, timeline) {
                self.episodes.insert(block.waiter, episode);
            }
            // inheritance can raise the owner between the lock call and the block
            if let Some(owner) = block.owner {
                self.note_boost(owner, timeline.priority(owner), t.time_ns);
            }
        }
        self.note_boost(t.key, t.priority, t.time_ns);
    }

    /// Closes the episodes still open at the end of the trace.
    pub fn finish(mut self, end_ns: u64, _timeline: &Timeline) -> (Vec<Inversion>, Vec<Boost>) {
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

    fn finish_episode(&mut self, waiter: ThreadKey) {
        let episode = self.episodes.remove(&waiter);
        if let Some(found) = episode.and_then(|e| e.into_inversion(self.min_duration_ns)) {
            self.found.push(found);
        }
    }

    /// Credits every run's unjudged part up to `now_ns` to the episodes it
    /// inverts, then restarts it at `now_ns`.
    fn credit_open_runs(&mut self, now_ns: u64) {
        // most events come with no wait open: then only the starts move
        self.holders.clear();
        if !self.episodes.is_empty() {
            self.running.clear();
            let priorities = self.segments.iter().map(|s| s.and_then(|s| s.priority));
            self.running.extend(priorities);
            let (episodes, cpus, running) = (&self.episodes, &self.cpus, &self.running);
            self.holders.extend(episodes.iter().map(|(waiter, e)| {
                let end = chain_end(episodes, e);
                let owner_cpus = cpus.get(&end.owner).copied().unwrap_or(0);
                (*waiter, end.owner_holder(owner_cpus, running))
            }));
        }
        for (cpu, seg) in self.segments.iter_mut().enumerate() {
            let Some(seg) = seg.as_mut() else { continue };
            let start_ns = seg.start_ns;
            // a timestamp going back must not reopen time already judged
            seg.start_ns = start_ns.max(now_ns);
            let Some(priority) = seg.priority.filter(|_| now_ns > start_ns) else {
                continue;
            };
            for (waiter, holder) in &self.holders {
                let Some(e) = self.episodes.get_mut(waiter) else {
                    continue;
                };
                if e.inverted_by(seg.key, priority, holder) {
                    e.credit(seg.key, priority, cpu as u8, (start_ns, now_ns), holder);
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
        for e in self.episodes.values_mut() {
            if e.raised_to(key, priority) {
                e.boosted = true;
                self.boosts.push(Boost {
                    sync_p: e.sync_p,
                    owner: ThreadPrio {
                        pid: key.pid,
                        tid: key.tid,
                        priority,
                    },
                    from_priority: e.owner_priority,
                    waiter: e.waiter,
                    time_ns,
                });
            }
        }
    }
}

/// How many owners blocked on further mutexes are followed.
const MAX_CHAIN: usize = 8;

/// The episode whose owner `e`'s wait depends on: `e` itself, or, while its
/// owner is blocked on another mutex, the last episode of that chain.
fn chain_end<'a>(episodes: &'a HashMap<ThreadKey, Episode>, mut e: &'a Episode) -> &'a Episode {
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
