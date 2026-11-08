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

//! One mutex wait as the inversion finder follows it: what held while the
//! waiter was blocked, and which medium threads ran meanwhile.

use crate::inversion::{Inversion, ThreadPrio};
use crate::sync::Block;
use crate::timeline::{ThreadKey, Timeline, Transition};
use ichnos_kev::ThreadState;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy)]
struct Span {
    first_ns: u64,
    last_ns: u64,
}

#[derive(Debug, Clone, Copy)]
struct MediumRun {
    run_ns: u64,
    priority: u32,
    /// The CPU of its first slice.
    cpu: u8,
}

#[derive(Debug)]
pub(crate) struct Episode {
    pub(crate) sync_p: u64,
    /// As reported: the priorities at the lock call and the block.
    pub(crate) waiter: ThreadPrio,
    pub(crate) owner: ThreadKey,
    pub(crate) owner_priority: u32,
    /// As they are now, for judging the next piece of time.
    owner_state: Option<ThreadState>,
    owner_now: u32,
    owner_cpu: u8,
    waiter_now: u32,
    span: Option<Span>,
    mediums: BTreeMap<ThreadKey, MediumRun>,
    pub(crate) boosted: bool,
}

impl Episode {
    /// `None` when the block lacks what the rule needs (an unresolved wait).
    pub(crate) fn new(block: &Block, timeline: &Timeline) -> Option<Self> {
        let owner = block.owner?;
        let owner_priority = block.owner_priority?;
        let priority = block.waiter_priority?;
        let known = timeline.thread(owner);
        Some(Self {
            sync_p: block.sync_p?,
            waiter: ThreadPrio {
                pid: block.waiter.pid,
                tid: block.waiter.tid,
                priority,
            },
            owner,
            owner_priority,
            owner_state: known.map(|o| o.state),
            owner_now: known.and_then(|o| o.priority).unwrap_or(owner_priority),
            owner_cpu: known.and_then(|o| o.cpu).unwrap_or(block.cpu),
            waiter_now: priority,
            span: None,
            mediums: BTreeMap::new(),
            boosted: false,
        })
    }

    /// Takes in a state change of the owner or the waiter.
    pub(crate) fn observe(&mut self, t: &Transition) {
        if t.key == self.owner {
            self.owner_state = Some(t.to);
            self.owner_now = t.priority.unwrap_or(self.owner_now);
            if t.to == ThreadState::Running {
                self.owner_cpu = t.cpu;
            }
        }
        if t.key.pid == self.waiter.pid && t.key.tid == self.waiter.tid {
            self.waiter_now = t.priority.unwrap_or(self.waiter_now);
        }
    }

    /// The mutex passed to `owner`, another waiter whose wait just ended.
    pub(crate) fn hand_off(&mut self, owner: ThreadKey, timeline: &Timeline) {
        let known = timeline.thread(owner);
        self.owner = owner;
        self.owner_state = known.map(|o| o.state);
        self.owner_now = known.and_then(|o| o.priority).unwrap_or(self.owner_now);
        self.owner_priority = self.owner_now;
        self.owner_cpu = known.and_then(|o| o.cpu).unwrap_or(self.owner_cpu);
        self.boosted = false;
    }

    /// Whether `key` showing `priority` is the owner's first rise to the
    /// waiter's current priority.
    pub(crate) fn raised_to(&self, key: ThreadKey, priority: u32) -> bool {
        key == self.owner
            && !self.boosted
            && self.owner_priority < self.waiter_now
            && priority >= self.waiter_now
    }

    /// Whether `key` running at `priority` inverts this wait, given the
    /// priority of the thread running on each CPU.
    pub(crate) fn inverted_by(
        &self,
        key: ThreadKey,
        priority: u32,
        running: &[Option<u32>],
    ) -> bool {
        let waiter = ThreadKey {
            pid: self.waiter.pid,
            tid: self.waiter.tid,
        };
        // a free owner CPU means the owner is only waiting to be dispatched
        let owner_cpu = running.get(usize::from(self.owner_cpu)).copied().flatten();
        key != waiter
            && key != self.owner
            && self.owner_state == Some(ThreadState::Ready)
            && owner_cpu.is_some_and(|p| p > self.owner_now)
            && self.owner_now < priority
            && priority < self.waiter_now
    }

    pub(crate) fn credit(
        &mut self,
        key: ThreadKey,
        priority: u32,
        cpu: u8,
        start_ns: u64,
        end_ns: u64,
    ) {
        let span = self.span.get_or_insert(Span {
            first_ns: start_ns,
            last_ns: end_ns,
        });
        span.first_ns = span.first_ns.min(start_ns);
        span.last_ns = span.last_ns.max(end_ns);
        let run = self.mediums.entry(key).or_insert(MediumRun {
            run_ns: 0,
            priority,
            cpu,
        });
        run.run_ns += end_ns - start_ns;
    }

    /// The finding, if any medium ran for at least `min_duration_ns`.
    pub(crate) fn into_inversion(self, min_duration_ns: u64) -> Option<Inversion> {
        let span = self.span?;
        let duration_ns = span.last_ns - span.first_ns;
        if duration_ns < min_duration_ns {
            return None;
        }
        let (key, run) = self
            .mediums
            .iter()
            .max_by_key(|(key, r)| (r.run_ns, **key))?;
        Some(Inversion {
            sync_p: self.sync_p,
            owner: ThreadPrio {
                pid: self.owner.pid,
                tid: self.owner.tid,
                priority: self.owner_priority,
            },
            waiter: self.waiter,
            medium: ThreadPrio {
                pid: key.pid,
                tid: key.tid,
                priority: run.priority,
            },
            start_ns: span.first_ns,
            duration_ns,
            cpu: run.cpu,
            medium_ns: self.mediums.values().map(|r| r.run_ns).sum(),
        })
    }
}
