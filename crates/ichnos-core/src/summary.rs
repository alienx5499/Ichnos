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

//! The result of one analysis, in a form reports and baselines can store.

use crate::inversion::{Boost, Inversion};
use crate::ipc::{IpcBoost, IpcInversion};
use crate::latency::Stats;
use crate::sem::SemStall;
use crate::sync::{Block, SyncKind};
use crate::timeline::ThreadKey;
use serde::{Deserialize, Serialize};

/// Bumped when a field changes meaning; added fields keep the version.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    /// [`SCHEMA_VERSION`] when written; 0 for summaries from before it.
    #[serde(default)]
    pub schema_version: u32,
    pub trace: TraceFacts,
    /// The analysed process; `None` when all processes were analysed.
    pub process: Option<ProcessFacts>,
    /// Text of the run-start marker (user event 1), if the trace has one.
    pub run_start: Option<String>,
    /// Text of the program's own summary marker (user event 2).
    pub run_summary: Option<String>,
    pub inversions: Vec<Inversion>,
    pub inversion_totals: InversionTotals,
    pub boosts: Vec<Boost>,
    /// Semaphore waits held up by a lower thread while a likely holder of
    /// the waiter's process sat Ready; a semaphore has no owner to boost.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sem_stalls: Vec<SemStall>,
    /// Message waits held up by a medium thread while the server, below
    /// the client, sat Ready: no priority inheritance over the channel.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ipc_inversions: Vec<IpcInversion>,
    /// Servers seen raised to a blocked client's priority.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ipc_boosts: Vec<IpcBoost>,
    /// Message waits (`SEND` or `REPLY`) whose server the trace names.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ipc_waits: u64,
    pub markers: MarkerStats,
    pub waits: WaitTotals,
    /// Mutex waits that could not be judged for inversion: the trace lacks
    /// the mutex address, its owner, or the owner's or waiter's priority.
    #[serde(default)]
    pub unresolved_mutex_waits: u64,
    /// Mutex waits a condvar waiter entered when signalled while the mutex
    /// was held; no lock call names the mutex, so they are not judged.
    #[serde(default)]
    pub condvar_requeues: u64,
    pub threads: Vec<ThreadSummary>,
}

impl Summary {
    /// Boosts of the inversion's owner or `via` thread (pid and tid) on its
    /// mutex within its time window: priority inheritance acting on it.
    pub fn boosts_during(&self, i: &Inversion) -> usize {
        let holders = [Some(i.owner), i.via].map(|t| t.map(|t| t.key()));
        let window = i.start_ns..=i.start_ns.saturating_add(i.duration_ns);
        self.boosts
            .iter()
            .filter(|b| b.sync_p == i.sync_p && holders.contains(&Some(b.owner.key())))
            .filter(|b| window.contains(&b.time_ns))
            .count()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceFacts {
    pub cpu_num: u8,
    pub cycles_per_sec: u64,
    pub sysname: Option<String>,
    pub release: Option<String>,
    pub machine: Option<String>,
    pub nodename: Option<String>,
    pub events: u64,
    pub start_ns: u64,
    pub end_ns: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessFacts {
    pub pid: u32,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InversionTotals {
    pub count: u64,
    pub total_ns: u64,
    pub worst_ns: u64,
}

impl InversionTotals {
    pub fn of(inversions: &[Inversion]) -> Self {
        Self {
            count: inversions.len() as u64,
            total_ns: inversions.iter().map(|i| i.duration_ns).sum(),
            worst_ns: inversions.iter().map(|i| i.duration_ns).max().unwrap_or(0),
        }
    }
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// Figures from the run's `TraceEvent()` markers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkerStats {
    pub loops: u64,
    pub deadline_misses: u64,
    /// Wake time minus ideal release (marker 10).
    pub wake_latency: Option<Stats>,
    /// Loop end minus wake (marker 11).
    pub response: Option<Stats>,
    /// Lock request to acquired, trace clock (markers 20, 21).
    pub lock_wait: Option<Stats>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitTotals {
    pub mutex: WaitStat,
    pub semaphore: WaitStat,
}

impl WaitTotals {
    pub fn add(&mut self, record: WaitRecord) {
        let stat = match record.kind {
            SyncKind::Mutex => &mut self.mutex,
            SyncKind::Semaphore => &mut self.semaphore,
        };
        stat.merge(WaitStat {
            count: 1,
            worst: Some(record),
        });
    }

    pub fn merge(&mut self, other: WaitTotals) {
        self.mutex.merge(other.mutex);
        self.semaphore.merge(other.semaphore);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitStat {
    pub count: u64,
    pub worst: Option<WaitRecord>,
}

impl WaitStat {
    fn merge(&mut self, other: WaitStat) {
        self.count += other.count;
        let longer = |w: &WaitRecord| {
            self.worst
                .as_ref()
                .map_or(true, |m| w.duration_ns > m.duration_ns)
        };
        if let Some(worst) = other.worst.filter(longer) {
            self.worst = Some(worst);
        }
    }
}

/// One finished wait on a sync object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitRecord {
    pub kind: SyncKind,
    pub sync_p: Option<u64>,
    pub waiter: ThreadKey,
    pub waiter_priority: Option<u32>,
    /// `None` when the trace does not name a holder (always for semaphores).
    pub owner: Option<ThreadKey>,
    pub owner_priority: Option<u32>,
    pub start_ns: u64,
    pub duration_ns: u64,
}

impl WaitRecord {
    pub fn new(block: &Block, end_ns: u64) -> Self {
        Self {
            kind: block.kind,
            sync_p: block.sync_p,
            waiter: block.waiter,
            waiter_priority: block.waiter_priority,
            owner: block.owner,
            owner_priority: block.owner_priority,
            start_ns: block.start_ns,
            duration_ns: end_ns.saturating_sub(block.start_ns),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadSummary {
    pub pid: u32,
    pub tid: u32,
    pub name: Option<String>,
    /// Last priority and policy seen.
    pub priority: Option<u32>,
    pub policy: Option<u32>,
    /// Ready (after a block) to running.
    pub wakeup: Option<Stats>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::ThreadPrio;

    fn t(pid: u32, tid: u32, priority: u32) -> ThreadPrio {
        ThreadPrio { pid, tid, priority }
    }

    fn summary(inversion: &Inversion, boosts: Vec<Boost>) -> Summary {
        Summary {
            schema_version: SCHEMA_VERSION,
            trace: TraceFacts {
                cpu_num: 1,
                cycles_per_sec: 1,
                sysname: None,
                release: None,
                machine: None,
                nodename: None,
                events: 0,
                start_ns: 0,
                end_ns: 1_000,
            },
            process: None,
            run_start: None,
            run_summary: None,
            inversions: vec![inversion.clone()],
            inversion_totals: InversionTotals::of(std::slice::from_ref(inversion)),
            boosts,
            sem_stalls: Vec::new(),
            ipc_inversions: Vec::new(),
            ipc_boosts: Vec::new(),
            ipc_waits: 0,
            markers: MarkerStats::default(),
            waits: WaitTotals::default(),
            unresolved_mutex_waits: 0,
            condvar_requeues: 0,
            threads: Vec::new(),
        }
    }

    #[test]
    fn counts_boosts_of_the_holder_by_pid_and_tid() {
        let i = Inversion {
            sync_p: 0x10,
            owner: t(1, 2, 10),
            via: Some(t(1, 6, 10)),
            waiter: t(1, 4, 30),
            medium: t(1, 3, 20),
            start_ns: 100,
            duration_ns: 50,
            cpu: 0,
            medium_ns: 50,
        };
        let boost = |owner: ThreadPrio, sync_p, time_ns| Boost {
            sync_p,
            owner,
            from_priority: 10,
            waiter: i.waiter,
            time_ns,
        };
        let boosts = vec![
            boost(t(1, 2, 30), 0x10, 100),
            boost(t(1, 6, 30), 0x10, 150),
            // same tid in another process
            boost(t(9, 2, 30), 0x10, 120),
            // another mutex, or outside the window
            boost(t(1, 2, 30), 0x20, 120),
            boost(t(1, 2, 30), 0x10, 151),
        ];
        assert_eq!(summary(&i, boosts).boosts_during(&i), 2);
        let other_process = vec![boost(t(9, 2, 30), 0x10, 120)];
        assert_eq!(summary(&i, other_process).boosts_during(&i), 0);
    }
}
