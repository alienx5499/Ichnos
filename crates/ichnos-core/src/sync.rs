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

//! Who waits on which sync object, and who holds it.
//!
//! A QNX mutex is taken in user space; only a contended lock enters the
//! kernel. `SYNC_MUTEX_LOCK` entry then records the mutex address and its
//! current owner, and the calling thread (the one running on that CPU) goes
//! into `THMUTEX`. Semaphores have no owner, so their waits name no holder;
//! `SYNC_SEM_WAIT` entry records the semaphore address before `THSEM`.

use crate::fast_map::FastMap;
use crate::timeline::{ThreadKey, Timeline, Transition};
use crate::unjudged::Unjudged;
use ichnos_kev::{KernelCall, SyncCall, ThreadState};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::Entry;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncKind {
    Mutex,
    Semaphore,
}

impl SyncKind {
    /// The sync object a thread in `state` waits on, if it is a sync wait.
    fn of_state(state: ThreadState) -> Option<Self> {
        match state {
            ThreadState::Mutex | ThreadState::MuonMutex => Some(Self::Mutex),
            ThreadState::Sem => Some(Self::Semaphore),
            _ => None,
        }
    }
}

/// A thread blocked on a sync object, from the moment it blocked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wait {
    pub waiter: ThreadKey,
    pub waiter_priority: Option<u32>,
    pub kind: SyncKind,
    pub sync_p: Option<u64>,
    /// The owner when the waiter blocked; `None` when the trace does not say.
    pub owner: Option<ThreadKey>,
    pub owner_priority: Option<u32>,
    pub start_ns: u64,
    pub cpu: u8,
    /// A condvar waiter the kernel moved onto its mutex when signalled: no
    /// lock call names the mutex, yet nothing is missing from the trace.
    pub requeued: bool,
    /// A kernel-internal mutex (MUON_MUTEX), entered inside calls such as
    /// MsgReceive: no capture mode records its address or owner.
    pub kernel: bool,
    /// Why a mutex wait cannot be judged, if it cannot.
    pub unjudged: Option<Unjudged>,
}

impl Wait {
    /// A mutex wait that recording again with `tracelogger -w` would let
    /// ichnos judge: the trace has no thread priorities.
    pub fn is_unresolved_mutex(&self) -> bool {
        self.unjudged == Some(Unjudged::NoPriorities)
    }
}

/// What a state transition did to the waits.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    /// A wait that ended, with its end time.
    pub ended: Option<(Wait, u64)>,
    pub began: Option<Wait>,
}

/// A contended lock or semaphore wait call, until its caller blocks.
#[derive(Debug, Clone, Copy)]
struct Pending {
    caller: ThreadKey,
    kind: SyncKind,
    sync_p: u64,
    owner: Option<ThreadKey>,
    /// Read at the call: inheritance may raise it before the caller blocks.
    owner_priority: Option<u32>,
}

#[derive(Debug, Default)]
pub struct SyncModel {
    /// The last contended lock call, by CPU.
    pending: Vec<Option<Pending>>,
    waits: FastMap<ThreadKey, Wait>,
}

impl SyncModel {
    /// Notes a mutex lock or semaphore wait entry made by `caller`, the
    /// thread running on `cpu`.
    pub fn on_kernel_call(
        &mut self,
        cpu: u8,
        call: &KernelCall,
        caller: Option<ThreadKey>,
        timeline: &Timeline,
    ) {
        // any other record of a lock or wait (an exit, a narrow layout, no
        // caller) ends the CPU's pending call
        let pending = match call.sync_call() {
            Some(SyncCall::MutexLock(args)) => caller.zip(args).map(|(caller, args)| {
                // the owner word keeps only the pid's low 12 bits: a live
                // process other than the caller's with them owns the mutex
                let index = args.owner_pid_index();
                let pid = match caller.pid & 0xfff == index {
                    true => caller.pid,
                    false => timeline.live_pid_with_index(index).unwrap_or(caller.pid),
                };
                let owner = args.owner_tid().map(|tid| ThreadKey { pid, tid });
                Pending {
                    caller,
                    kind: SyncKind::Mutex,
                    sync_p: args.sync_p,
                    owner,
                    owner_priority: owner.and_then(|o| timeline.priority(o)),
                }
            }),
            Some(SyncCall::SemWait(sync_p)) => caller.zip(sync_p).map(|(caller, sync_p)| Pending {
                caller,
                kind: SyncKind::Semaphore,
                sync_p,
                owner: None,
                owner_priority: None,
            }),
            _ => return,
        };
        let cpu = usize::from(cpu);
        if self.pending.len() <= cpu {
            self.pending.resize(cpu + 1, None);
        }
        self.pending[cpu] = pending;
    }

    /// Applies `t` and returns the waits it began or ended in one step, valid only for this state.
    pub fn on_transition(&mut self, t: &Transition) -> Change {
        let kind = SyncKind::of_state(t.to);
        // a lock call is its caller's until the caller blocks or stops
        // running, or another thread runs on that CPU
        let cpu = usize::from(t.cpu);
        let pending = self.pending.get(cpu).copied().flatten();
        let stale = |p: &Pending| (p.caller == t.key) != (t.to == ThreadState::Running);
        if pending.is_some_and(|p| stale(&p)) {
            self.pending[cpu] = None;
        }
        let Some(kind) = kind else {
            let ended = self.waits.remove(&t.key).map(|b| (b, t.time_ns));
            return Change { ended, began: None };
        };
        let lock = pending.filter(|p| p.caller == t.key && p.kind == kind);
        let wait = Wait {
            waiter: t.key,
            waiter_priority: t.priority,
            kind,
            sync_p: lock.map(|p| p.sync_p),
            owner: lock.and_then(|p| p.owner),
            owner_priority: lock.and_then(|p| p.owner_priority),
            start_ns: t.time_ns,
            cpu: t.cpu,
            // shortcut: SYNC_CONDVAR_WAIT's mutex argument is not decoded, so
            // a requeue stays unjudged; decode it to judge these waits too
            requeued: lock.is_none()
                && kind == SyncKind::Mutex
                && t.from == Some(ThreadState::Condvar),
            kernel: t.to == ThreadState::MuonMutex,
            unjudged: None,
        };
        let judgeable = kind == SyncKind::Mutex && !wait.requeued && !wait.kernel;
        let lock_facts = lock.map(|p| (p.owner.map(|o| o.tid), p.owner_priority));
        let wait = Wait {
            unjudged: Unjudged::of(t.priority, lock_facts, t.from).filter(|_| judgeable),
            ..wait
        };
        let ended = match self.waits.entry(t.key) {
            Entry::Occupied(mut e) if e.get().kind == kind => {
                // the same wait logged again, e.g. on a priority change
                let same = e.get_mut();
                same.waiter_priority = t.priority.or(same.waiter_priority);
                return Change::default();
            }
            Entry::Occupied(mut e) => Some((std::mem::replace(e.get_mut(), wait), t.time_ns)),
            Entry::Vacant(e) => {
                e.insert(wait);
                None
            }
        };
        Change {
            ended,
            began: Some(wait),
        }
    }

    /// The waits not yet ended, by waiter.
    pub fn open_waits(&self) -> Vec<Wait> {
        let mut waits: Vec<Wait> = self.waits.values().copied().collect();
        waits.sort_by_key(|b| b.waiter);
        waits
    }
}
