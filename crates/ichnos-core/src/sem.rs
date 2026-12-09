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

//! Semaphore stalls. A semaphore has no owner, so the kernel cannot boost
//! the thread that will post it and the trace cannot name a holder. A
//! waiter in `SEM` is stalled while
//!
//! 1. a thread below the waiter's priority runs on a CPU the waiter's
//!    process has run on so far, and
//! 2. a thread of the waiter's process below that running thread is Ready:
//!    likely the holder, preempted.
//!
//! Every open run is cut at each thread state event and each slice is judged
//! against the state that held during it. All stalled slices within one wait
//! form one stall, from the first slice's start to the last's end. The lower
//! thread that ran longest is reported; a Ready thread below it is named the
//! likely holder only when it was the only one seen while that thread ran.

use crate::fast_map::FastMap;
use crate::runs::{cpu_bit, CpuSet, OpenRuns, Slice};
use crate::sync::{Change, SyncKind, Wait};
use crate::timeline::{ThreadKey, ThreadPrio, Transition};
use ichnos_kev::ThreadState;
use ready::{Holders, ReadySet};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ops::Bound;

#[path = "sem_ready.rs"]
mod ready;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemStall {
    /// Address of the semaphore; `None` when the trace lacks the wait call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_p: Option<u64>,
    pub waiter: ThreadPrio,
    /// The lower thread that ran longest during the stall, ahead of the
    /// waiter (and of `likely_holder`, when one was seen).
    pub medium: ThreadPrio,
    /// The one Ready thread of the waiter's process below `medium` while it
    /// ran, if only one was seen. A holder, not an owner: a semaphore has no
    /// owner, only a thread likely to post it; `owner` names mutex owners.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub likely_holder: Option<ThreadPrio>,
    pub start_ns: u64,
    pub duration_ns: u64,
    /// The CPU `medium` ran on.
    pub cpu: u8,
}

/// A semaphore wait and what stalled it so far.
#[derive(Debug)]
struct SemWait {
    wait: Wait,
    waiter_priority: u32,
    span: Option<(u64, u64)>,
    mediums: FastMap<ThreadKey, Run>,
}

/// One process's open semaphore waits.
#[derive(Debug, Default)]
struct ProcessWaits {
    /// By waiter priority, then waiter: a slice stalls the waits above it.
    by_priority: BTreeMap<(u32, ThreadKey), SemWait>,
    /// Each waiter's priority, the first half of its key.
    priority: FastMap<ThreadKey, u32>,
}

impl ProcessWaits {
    /// The highest waiter priority: no slice at or above it stalls.
    fn max_priority(&self) -> u32 {
        self.by_priority
            .last_key_value()
            .map_or(0, |((p, _), _)| *p)
    }

    fn insert(&mut self, open: SemWait) {
        let waiter = open.wait.waiter;
        self.remove(waiter);
        self.priority.insert(waiter, open.waiter_priority);
        self.by_priority
            .insert((open.waiter_priority, waiter), open);
    }

    fn remove(&mut self, waiter: ThreadKey) -> Option<SemWait> {
        let priority = self.priority.remove(&waiter)?;
        self.by_priority.remove(&(priority, waiter))
    }

    /// The waits whose waiter is above `priority`.
    fn above(&mut self, priority: u32) -> impl Iterator<Item = &mut SemWait> {
        let last = ThreadKey {
            pid: u32::MAX,
            tid: u32::MAX,
        };
        let from = (Bound::Excluded((priority, last)), Bound::Unbounded);
        self.by_priority.range_mut(from).map(|(_, w)| w)
    }
}

/// A lower thread's stalling run time within one wait.
#[derive(Debug)]
struct Run {
    priority: u32,
    cpu: u8,
    ns: u64,
    /// The Ready lower threads of the waiter's process while it ran.
    holders: Holders,
}

#[derive(Debug, Default)]
pub struct SemStallFinder {
    min_duration_ns: u64,
    runs: OpenRuns,
    /// The Ready threads and their priorities, by pid.
    ready: FastMap<u32, ReadySet>,
    /// The CPUs each process has run on so far.
    cpus: FastMap<u32, CpuSet>,
    /// The open semaphore waits, by the waiter's pid, then waiter.
    open: FastMap<u32, ProcessWaits>,
    found: Vec<SemStall>,
}

impl SemStallFinder {
    pub fn new(min_duration_ns: u64) -> Self {
        Self {
            min_duration_ns,
            ..Self::default()
        }
    }

    /// Feeds a transition and the sync model's change for the same event.
    pub fn on_transition(&mut self, t: &Transition, change: &Change) {
        self.credit(t.time_ns);
        self.runs.on_transition(t);
        if t.to == ThreadState::Running {
            *self.cpus.entry(t.key.pid).or_default() |= cpu_bit(t.cpu);
        }
        let ready = self.ready.entry(t.key.pid).or_default();
        match t.priority.filter(|_| t.to == ThreadState::Ready) {
            Some(priority) => ready.insert(t.key, priority),
            None => ready.remove(t.key),
        }
        if let Some((wait, _)) = change.ended {
            self.close(wait.waiter);
        }
        let began = change.began.filter(|b| b.kind == SyncKind::Semaphore);
        if let Some((wait, priority)) = began.and_then(|b| Some((b, b.waiter_priority?))) {
            let open = SemWait {
                wait,
                waiter_priority: priority,
                span: None,
                mediums: FastMap::default(),
            };
            self.open.entry(wait.waiter.pid).or_default().insert(open);
        }
    }

    /// Closes the stalls still open at the end of the trace.
    pub fn finish(mut self, end_ns: u64) -> Vec<SemStall> {
        self.credit(end_ns);
        let mut waiters: Vec<ThreadKey> = self
            .open
            .values()
            .flat_map(|w| w.priority.keys().copied())
            .collect();
        waiters.sort();
        for waiter in waiters {
            self.close(waiter);
        }
        self.found
            .sort_by_key(|s| (s.start_ns, s.waiter.pid, s.waiter.tid));
        self.found
    }

    fn close(&mut self, waiter: ThreadKey) {
        let Some(waits) = self.open.get_mut(&waiter.pid) else {
            return;
        };
        let Some(open) = waits.remove(waiter) else {
            return;
        };
        let Some((first_ns, last_ns)) = open.span else {
            return;
        };
        if last_ns - first_ns < self.min_duration_ns {
            return;
        }
        let Some((key, run)) = open.mediums.iter().max_by_key(|(key, r)| (r.ns, **key)) else {
            return;
        };
        self.found.push(SemStall {
            sync_p: open.wait.sync_p,
            waiter: waiter.at(open.waiter_priority),
            medium: key.at(run.priority),
            likely_holder: run.holders.likely(),
            start_ns: first_ns,
            duration_ns: last_ns - first_ns,
            cpu: run.cpu,
        });
    }

    /// Credits every run's unjudged part up to `now_ns` to the stalls it
    /// causes, then restarts it at `now_ns`.
    fn credit(&mut self, now_ns: u64) {
        let slices = self.runs.cut(now_ns);
        if slices.is_empty() {
            return;
        }
        for (pid, waits) in &mut self.open {
            let (Some(&cpus), Some(ready)) = (self.cpus.get(pid), self.ready.get(pid)) else {
                continue;
            };
            let Some(min_ready) = ready.min_priority() else {
                continue;
            };
            let max_priority = waits.max_priority();
            // the slices on this process's CPUs with a lower Ready thread of it
            let stalling = slices
                .iter()
                .filter(|s| cpus & cpu_bit(s.cpu) != 0 && s.priority > min_ready)
                .filter(|s| s.priority < max_priority);
            // each wait sees the slices in CPU order; waits are independent
            for s in stalling {
                // who is Ready below `s` is the same for every wait it stalls
                let mut holders = None;
                for open in waits.above(s.priority) {
                    let seen = *holders.get_or_insert_with(|| Holders::below(ready, s.priority));
                    open.stall(s, seen, now_ns);
                }
            }
        }
    }
}

impl SemWait {
    /// Counts `s`, a stalling slice that ends at `now_ns`, against this wait.
    fn stall(&mut self, s: &Slice, holders: Holders, now_ns: u64) {
        let span = self.span.get_or_insert((s.start_ns, now_ns));
        span.1 = now_ns;
        let run = self.mediums.entry(s.key).or_insert_with(|| Run {
            priority: s.priority,
            cpu: s.cpu,
            ns: 0,
            holders: Holders::Empty,
        });
        run.ns += now_ns - s.start_ns;
        run.holders.merge(holders);
    }
}
