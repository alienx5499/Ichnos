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
//! Every open run is cut at each thread state event and each piece is judged
//! against the state that held during it. All stalled pieces within one wait
//! form one stall, from the first piece's start to the last's end. The lower
//! thread that ran longest is reported; a Ready thread below it is named the
//! likely holder only when it was the only one seen while that thread ran.

use crate::runs::{cpu_bit, CpuSet, OpenRuns, Piece};
use crate::sync::{Block, Change, SyncKind};
use crate::timeline::{ThreadKey, ThreadPrio, Transition};
use ichnos_kev::ThreadState;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemStall {
    /// Address of the semaphore; `None` when the trace lacks the wait call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_p: Option<u64>,
    pub waiter: ThreadPrio,
    /// The lower thread that ran longest during the stall. Called `ran`, not
    /// `medium`: a medium sits between an owner and the waiter, and a
    /// semaphore has no owner to place it against.
    pub ran: ThreadPrio,
    /// The one Ready thread of the waiter's process below `ran` while it
    /// ran, if only one was seen. A holder, not an owner: a semaphore has no
    /// owner, only a thread likely to post it; `owner` names mutex owners.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub likely_holder: Option<ThreadPrio>,
    pub start_ns: u64,
    pub duration_ns: u64,
    /// The CPU `ran` ran on.
    pub cpu: u8,
}

/// A semaphore wait and what stalled it so far.
#[derive(Debug)]
struct Open {
    block: Block,
    waiter_priority: u32,
    span: Option<(u64, u64)>,
    ran: HashMap<ThreadKey, Run>,
}

/// A lower thread's stalling run time within one wait.
#[derive(Debug)]
struct Run {
    priority: u32,
    cpu: u8,
    ns: u64,
    /// The Ready lower threads of the waiter's process while it ran.
    holders: BTreeMap<ThreadKey, u32>,
}

#[derive(Debug, Default)]
pub struct SemStallFinder {
    min_duration_ns: u64,
    runs: OpenRuns,
    ready: HashMap<ThreadKey, u32>,
    /// The CPUs each process has run on so far.
    cpus: HashMap<u32, CpuSet>,
    open: HashMap<ThreadKey, Open>,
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
        match t.priority.filter(|_| t.to == ThreadState::Ready) {
            Some(priority) => self.ready.insert(t.key, priority),
            None => self.ready.remove(&t.key),
        };
        if let Some((block, _)) = change.ended {
            self.close(block.waiter);
        }
        let began = change.began.filter(|b| b.kind == SyncKind::Semaphore);
        if let Some((block, priority)) = began.and_then(|b| Some((b, b.waiter_priority?))) {
            let open = Open {
                block,
                waiter_priority: priority,
                span: None,
                ran: HashMap::new(),
            };
            self.open.insert(block.waiter, open);
        }
    }

    /// Closes the stalls still open at the end of the trace.
    pub fn finish(mut self, end_ns: u64) -> Vec<SemStall> {
        self.credit(end_ns);
        let mut waiters: Vec<ThreadKey> = self.open.keys().copied().collect();
        waiters.sort();
        for waiter in waiters {
            self.close(waiter);
        }
        self.found
            .sort_by_key(|s| (s.start_ns, s.waiter.pid, s.waiter.tid));
        self.found
    }

    fn close(&mut self, waiter: ThreadKey) {
        let Some(open) = self.open.remove(&waiter) else {
            return;
        };
        let Some((first_ns, last_ns)) = open.span else {
            return;
        };
        if last_ns - first_ns < self.min_duration_ns {
            return;
        }
        let Some((key, run)) = open.ran.iter().max_by_key(|(key, r)| (r.ns, **key)) else {
            return;
        };
        let mut holders = run.holders.iter();
        let likely_holder = match (holders.next(), holders.next()) {
            (Some((k, &p)), None) => Some(k.at(p)),
            _ => None,
        };
        self.found.push(SemStall {
            sync_p: open.block.sync_p,
            waiter: waiter.at(open.waiter_priority),
            ran: key.at(run.priority),
            likely_holder,
            start_ns: first_ns,
            duration_ns: last_ns - first_ns,
            cpu: run.cpu,
        });
    }

    /// Credits every run's unjudged part up to `now_ns` to the stalls it
    /// causes, then restarts it at `now_ns`.
    fn credit(&mut self, now_ns: u64) {
        for &Piece {
            key,
            priority,
            cpu,
            start_ns,
            ..
        } in self.runs.cut(now_ns)
        {
            for open in self.open.values_mut() {
                let pid = open.block.waiter.pid;
                let on_cpu = self.cpus.get(&pid).copied().unwrap_or(0) & cpu_bit(cpu);
                if priority >= open.waiter_priority || on_cpu == 0 {
                    continue;
                }
                let mut lower = self
                    .ready
                    .iter()
                    .filter(|(k, &p)| k.pid == pid && p < priority)
                    .peekable();
                if lower.peek().is_none() {
                    continue;
                }
                let span = open.span.get_or_insert((start_ns, now_ns));
                span.1 = now_ns;
                let run = open.ran.entry(key).or_insert_with(|| Run {
                    priority,
                    cpu,
                    ns: 0,
                    holders: BTreeMap::new(),
                });
                run.ns += now_ns - start_ns;
                run.holders.extend(lower.map(|(k, &p)| (*k, p)));
            }
        }
    }
}
