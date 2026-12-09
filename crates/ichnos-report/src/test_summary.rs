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

//! In-memory summaries for rendering tests, so a formatting check needs no
//! trace file. Starts empty: one second of trace, process 1, no findings.

use ichnos_core::{
    InversionTotals, MarkerStats, ProcessFacts, Stats, Summary, SyncKind, ThreadKey, ThreadSummary,
    TraceFacts, WaitRecord, WaitTotals, SCHEMA_VERSION,
};

pub struct SummaryBuilder(Summary);

impl Default for SummaryBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl SummaryBuilder {
    pub fn new() -> Self {
        Self(Summary {
            schema_version: SCHEMA_VERSION,
            trace: TraceFacts {
                cpu_num: 1,
                cycles_per_sec: 1_000_000_000,
                sysname: None,
                release: None,
                machine: None,
                nodename: None,
                events: 0,
                start_ns: 1_000,
                end_ns: 1_000_001_000,
            },
            process: Some(ProcessFacts {
                pid: 1,
                name: Some("demo".into()),
            }),
            run_start: None,
            run_summary: None,
            inversions: Vec::new(),
            inversion_totals: InversionTotals::default(),
            boosts: Vec::new(),
            sem_stalls: Vec::new(),
            ipc_inversions: Vec::new(),
            ipc_boosts: Vec::new(),
            ipc_waits: 0,
            markers: MarkerStats::default(),
            waits: WaitTotals::default(),
            unresolved_mutex_waits: 0,
            condvar_requeues: 0,
            unjudged_mutex_waits: Default::default(),
            threads: Vec::new(),
            processes: Vec::new(),
        })
    }

    /// The `--all` scope: no single process.
    pub fn all_processes(mut self) -> Self {
        self.0.process = None;
        self
    }

    pub fn thread(mut self, pid: u32, tid: u32, name: &str, wakeup: Option<Stats>) -> Self {
        self.0.threads.push(ThreadSummary {
            pid,
            tid,
            name: Some(name.into()),
            priority: Some(10),
            policy: Some(2),
            wakeup,
        });
        self
    }

    /// A semaphore wait by `pid`/`tid`, `start_ns` after trace start.
    pub fn sem_wait(mut self, pid: u32, tid: u32, start_ns: u64, duration_ns: u64) -> Self {
        let record = WaitRecord {
            kind: SyncKind::Semaphore,
            sync_p: None,
            waiter: ThreadKey { pid, tid },
            waiter_priority: Some(10),
            owner: None,
            owner_priority: None,
            start_ns: self.0.trace.start_ns + start_ns,
            duration_ns,
            open_at_start: false,
            open_at_end: false,
        };
        self.0.waits.add(record);
        self
    }

    pub fn build(self) -> Summary {
        self.0
    }
}

/// Stats with every percentile at `max_ns`, `count` samples.
pub fn stats(count: u64, max_ns: u64) -> Stats {
    Stats {
        count,
        min_ns: max_ns,
        p50_ns: max_ns,
        p90_ns: max_ns,
        p99_ns: max_ns,
        max_ns,
    }
}
