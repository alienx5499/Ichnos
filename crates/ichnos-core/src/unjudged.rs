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

//! Why a mutex wait could not be judged for inversion. Only a missing
//! priority (a normal-mode trace) is something the user can fix by recording
//! again; every other cause is counted as a wait the trace cannot settle.

use crate::gate::{fail_if, Check, Detail, WAITS_RESOLVED};
use ichnos_kev::ThreadState;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unjudged {
    /// No thread priorities: the trace was recorded without `-w`.
    NoPriorities,
    /// The lock call read no owner: the owner was releasing the mutex.
    OwnerReleasing,
    /// The lock call named an owner the trace never showed with a priority.
    OwnerUnseen,
    /// Blocked when first seen: the wait began before the trace.
    OpenAtStart,
    /// A thread that was not running put on the mutex by the kernel
    /// (a condvar broadcast or an rwlock), with no lock call of its own.
    KernelMoved,
    /// A running thread blocked with no lock call logged for it.
    NoLockCall,
}

impl Unjudged {
    /// The cause for a mutex wait entered from `from`, given what its lock
    /// call (`lock`: owner and owner priority) and its own event recorded.
    pub fn of(
        waiter_priority: Option<u32>,
        lock: Option<(Option<u32>, Option<u32>)>,
        from: Option<ThreadState>,
    ) -> Option<Self> {
        if waiter_priority.is_none() {
            return Some(Self::NoPriorities);
        }
        match (lock, from) {
            (Some((None, _)), _) => Some(Self::OwnerReleasing),
            (Some((Some(_), None)), _) => Some(Self::OwnerUnseen),
            (Some(_), _) => None,
            (None, None | Some(ThreadState::Create)) => Some(Self::OpenAtStart),
            (None, Some(ThreadState::Running)) => Some(Self::NoLockCall),
            (None, Some(_)) => Some(Self::KernelMoved),
        }
    }
}

/// Mutex waits not judged for a cause the user cannot fix, by cause.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnjudgedWaits {
    pub owner_releasing: u64,
    pub owner_unseen: u64,
    pub open_at_start: u64,
    pub kernel_moved: u64,
    pub no_lock_call: u64,
}

impl UnjudgedWaits {
    pub fn add(&mut self, cause: Unjudged) {
        match cause {
            Unjudged::NoPriorities => {}
            Unjudged::OwnerReleasing => self.owner_releasing += 1,
            Unjudged::OwnerUnseen => self.owner_unseen += 1,
            Unjudged::OpenAtStart => self.open_at_start += 1,
            Unjudged::KernelMoved => self.kernel_moved += 1,
            Unjudged::NoLockCall => self.no_lock_call += 1,
        }
    }

    pub fn merge(&mut self, o: &Self) {
        self.owner_releasing += o.owner_releasing;
        self.owner_unseen += o.owner_unseen;
        self.open_at_start += o.open_at_start;
        self.kernel_moved += o.kernel_moved;
        self.no_lock_call += o.no_lock_call;
    }

    pub fn total(&self) -> u64 {
        self.owner_releasing
            + self.owner_unseen
            + self.open_at_start
            + self.kernel_moved
            + self.no_lock_call
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }
}

/// A mutex wait without priorities may hide an inversion, so "no inversion"
/// only holds when every wait has them; `known` waits are reported, not failed.
pub(crate) fn waits_resolved(unresolved: &[u64], known: UnjudgedWaits) -> Check {
    let total: u64 = unresolved.iter().sum();
    Check {
        name: WAITS_RESOLVED,
        status: fail_if(total > 0),
        detail: Detail::Waits {
            runs: unresolved.len(),
            runs_with: unresolved.iter().filter(|&&n| n > 0).count(),
            unresolved: total,
            known,
        },
    }
}
