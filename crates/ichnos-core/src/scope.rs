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

//! Keeps what the whole trace yielded to the processes `in_scope` admits.

use crate::fast_map::{FastMap, FastSet};
use crate::inversion::{Boost, Inversion, InversionFinder};
use crate::ipc::{IpcFinder, IpcFindings};
use crate::sem::{SemStall, SemStallFinder};
use crate::summary::{WaitRecord, WaitTotals};
use crate::sync::Wait;
use crate::timeline::ThreadKey;
use std::collections::HashMap;

/// Every finder's findings, kept to the waiters `in_scope` admits.
pub(crate) fn findings(
    finder: InversionFinder,
    stalls: SemStallFinder,
    ipc: IpcFinder,
    end_ns: u64,
    in_scope: impl Fn(u32) -> bool,
) -> (Vec<Inversion>, Vec<Boost>, Vec<SemStall>, IpcFindings) {
    let (mut inversions, mut boosts) = finder.finish(end_ns);
    inversions.retain(|i| in_scope(i.waiter.pid));
    boosts.retain(|b| in_scope(b.waiter.pid));
    let mut sem_stalls = stalls.finish(end_ns);
    sem_stalls.retain(|s| in_scope(s.waiter.pid));
    let mut ipc = ipc.finish(end_ns);
    ipc.inversions.retain(|i| in_scope(i.client.pid));
    ipc.boosts.retain(|b| in_scope(b.client.pid));
    (inversions, boosts, sem_stalls, ipc)
}

/// Ended waits per process plus the `open` ones, kept to the processes
/// `in_scope` admits; `blocked_when_seen` marks waits begun before the trace.
pub(crate) fn waits(
    ended: FastMap<u32, WaitTotals>,
    open: Vec<Wait>,
    blocked_when_seen: &FastSet<ThreadKey>,
    end_ns: u64,
    in_scope: impl Fn(u32) -> bool,
) -> WaitTotals {
    let mut waits = WaitTotals::default();
    for (_, totals) in ended.into_iter().filter(|(p, _)| in_scope(*p)) {
        waits.merge(totals);
    }
    // still blocked when the trace ends: the wait lasted at least this long
    for wait in open.into_iter().filter(|w| in_scope(w.waiter.pid)) {
        let mut record = WaitRecord::new(&wait, end_ns);
        record.open_at_start = blocked_when_seen.contains(&wait.waiter);
        record.open_at_end = true;
        waits.add(record);
    }
    waits
}

/// Sum of the per-process `counts` that `in_scope` admits.
pub(crate) fn sum<S>(counts: &HashMap<u32, u64, S>, in_scope: impl Fn(u32) -> bool) -> u64 {
    counts
        .iter()
        .filter(|(p, _)| in_scope(**p))
        .map(|(_, n)| n)
        .sum()
}
