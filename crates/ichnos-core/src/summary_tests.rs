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
        processes: Vec::new(),
    }
}

#[test]
fn counts_boosts_of_the_owner_by_pid_and_tid() {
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

#[test]
fn named_marker_stats_skip_missing_ones_in_order() {
    let stats = Stats {
        count: 1,
        min_ns: 1,
        p50_ns: 1,
        p90_ns: 1,
        p99_ns: 1,
        max_ns: 1,
    };
    let m = MarkerStats {
        lock_wait: Some(stats),
        wake_latency: Some(stats),
        ..MarkerStats::default()
    };
    let names: Vec<&str> = m.named().into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["wake latency", "lock wait"]);
}

#[test]
fn inversion_totals_count_sum_and_take_the_worst_duration() {
    let totals = InversionTotals::of_durations([5, 20, 7]);
    assert_eq!(
        (totals.count, totals.total_ns, totals.worst_ns),
        (3, 32, 20)
    );
    assert_eq!(
        InversionTotals::of_durations([]),
        InversionTotals::default()
    );
}
