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
    waiter_now: u32,
    /// The end of the owner's chain of mutex waits at the first slice it
    /// held up; `None` while the owner itself did.
    chain_end: Option<ThreadPrio>,
    span: Option<Span>,
    mediums: BTreeMap<ThreadKey, MediumRun>,
    pub(crate) boosted: bool,
}

/// The thread a wait depends on during one piece of time.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Holder {
    thread: ThreadPrio,
    /// Runnable, yet every CPU it may run on is busy above its priority.
    kept_off: bool,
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
            waiter_now: priority,
            chain_end: None,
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

    /// The owner as it is now, given the priority of the thread running on
    /// each CPU and the CPUs the owner has run on.
    pub(crate) fn owner_holder(&self, cpus: CpuSet, running: &[Option<u32>]) -> Holder {
        let ready = self.owner_state == Some(ThreadState::Ready);
        Holder {
            thread: ThreadPrio {
                pid: self.owner.pid,
                tid: self.owner.tid,
                priority: self.owner_now,
            },
            kept_off: ready && kept_off(self.owner_now, cpus, running),
        }
    }

    /// Whether `key` running at `priority` inverts this wait while it
    /// depends on `holder`.
    pub(crate) fn inverted_by(&self, key: ThreadKey, priority: u32, holder: &Holder) -> bool {
        let waiter = ThreadKey {
            pid: self.waiter.pid,
            tid: self.waiter.tid,
        };
        key != waiter
            && key != self.owner
            && holder.kept_off
            && holder.thread.priority < priority
            && priority < self.waiter_now
    }

    pub(crate) fn credit(
        &mut self,
        key: ThreadKey,
        priority: u32,
        cpu: u8,
        (start_ns, end_ns): (u64, u64),
        holder: &Holder,
    ) {
        let direct = holder.thread.pid == self.owner.pid && holder.thread.tid == self.owner.tid;
        if !direct {
            self.chain_end.get_or_insert(holder.thread);
        }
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
        let owner = ThreadPrio {
            pid: self.owner.pid,
            tid: self.owner.tid,
            priority: self.owner_priority,
        };
        Some(Inversion {
            sync_p: self.sync_p,
            owner: self.chain_end.unwrap_or(owner),
            via: self.chain_end.map(|_| owner),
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

/// CPUs as bits, CPU 0 lowest.
pub(crate) type CpuSet = u64;

/// `cpu` as a [`CpuSet`]; shortcut: CPUs from 64 up are left out (empty
/// set), widen the set if QNX ever runs on more.
pub(crate) fn cpu_bit(cpu: u8) -> CpuSet {
    1u64.checked_shl(u32::from(cpu)).unwrap_or(0)
}

/// Whether every CPU in `cpus` (any CPU when the set is empty) runs a thread
/// above `priority`. A free CPU counts as priority 0: the thread is only
/// waiting to be dispatched there. The trace has no runmask, so the CPUs a
/// thread has run on stand in for those it may run on.
fn kept_off(priority: u32, cpus: CpuSet, running: &[Option<u32>]) -> bool {
    let allowed =
        |cpu: usize| cpus == 0 || cpus.checked_shr(cpu as u32).is_some_and(|s| s & 1 == 1);
    running
        .iter()
        .enumerate()
        .filter(|(cpu, _)| allowed(*cpu))
        .map(|(_, p)| p.unwrap_or(0))
        .min()
        .is_some_and(|p| p > priority)
}
