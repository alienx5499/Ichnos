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

//! Small hand-built event sequences, one scheduling story each.

mod common;

use common::{at, header, key, lock, prio, run, thread, user, MUTEX, PID};
use ichnos_core::{analyze, AnalysisError, Config, MarkerSchema, Scope, SyncKind};
use ichnos_kev::{Class, Event, EventKind, ProcessEvent, ThreadState, UserData};
use ThreadState::{Mutex, NanoSleep, Ready, Running, Sem};

/// Low holds the mutex; high blocks on it at 120; medium runs 120..5120.
fn classic_inversion() -> Vec<Event> {
    vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(100, 0, PID, 2, Ready, 10),
        thread(100, 0, PID, 4, Running, 30),
        lock(110, 0, 2),
        thread(120, 0, PID, 4, Mutex, 30),
        thread(120, 0, PID, 3, Running, 20),
        thread(5120, 0, PID, 3, NanoSleep, 20),
        thread(5120, 0, PID, 2, Running, 10),
        thread(5200, 0, PID, 4, Ready, 30),
        thread(5200, 0, PID, 2, Ready, 10),
        thread(5210, 0, PID, 4, Running, 30),
    ]
}

#[test]
fn names_owner_waiter_and_medium() {
    let s = run(classic_inversion(), 0);
    assert_eq!(s.inversions.len(), 1, "{:?}", s.inversions);
    let inv = &s.inversions[0];
    assert_eq!(
        (inv.owner, inv.waiter, inv.medium),
        (prio(2, 10), prio(4, 30), prio(3, 20))
    );
    assert_eq!((inv.sync_p, inv.cpu), (MUTEX, 0));
    assert_eq!((inv.start_ns, inv.duration_ns), (120_000, 5_000_000));
    assert_eq!(s.inversion_totals.count, 1);
    assert_eq!(s.inversion_totals.max_ns, 5_000_000);
    assert_eq!(s.waits.mutex.count, 1);
    let worst = s.waits.mutex.worst.as_ref().unwrap();
    assert_eq!(
        (worst.owner, worst.owner_priority),
        (Some(key(2)), Some(10))
    );
    assert_eq!((worst.waiter, worst.waiter_priority), (key(4), Some(30)));
    assert_eq!(worst.duration_ns, 5_080_000);
    assert!(s.boosts.is_empty());
}

#[test]
fn no_inversion_when_medium_never_runs() {
    let events = vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(100, 0, PID, 2, Ready, 10),
        thread(100, 0, PID, 4, Running, 30),
        lock(110, 0, 2),
        thread(120, 0, PID, 4, Mutex, 30),
        thread(120, 0, PID, 2, Running, 10),
        // medium wakes but only runs on the other CPU
        thread(500, 1, PID, 3, Running, 20),
        thread(2120, 0, PID, 4, Ready, 30),
        thread(2130, 0, PID, 4, Running, 30),
    ];
    let s = run(events, 0);
    assert!(s.inversions.is_empty(), "{:?}", s.inversions);
    assert_eq!(s.waits.mutex.count, 1);
}

#[test]
fn semaphore_wait_has_no_owner_and_no_inversion() {
    let events = vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(100, 0, PID, 4, Running, 30),
        thread(120, 0, PID, 4, Sem, 30),
        thread(120, 0, PID, 3, Running, 20),
        thread(3120, 0, PID, 4, Ready, 30),
        thread(3130, 0, PID, 4, Running, 30),
    ];
    let s = run(events, 0);
    assert!(s.inversions.is_empty());
    assert_eq!(s.waits.semaphore.count, 1);
    let worst = s.waits.semaphore.worst.as_ref().unwrap();
    assert_eq!(worst.kind, SyncKind::Semaphore);
    assert_eq!((worst.owner, worst.sync_p), (None, None));
    assert_eq!((worst.waiter, worst.waiter_priority), (key(4), Some(30)));
    assert_eq!(worst.duration_ns, 3_000_000);
}

#[test]
fn threshold_drops_short_episodes() {
    assert_eq!(run(classic_inversion(), 4_000_000).inversions.len(), 1);
    assert_eq!(run(classic_inversion(), 5_000_000).inversions.len(), 1);
    let s = run(classic_inversion(), 5_000_001);
    assert!(s.inversions.is_empty());
    assert_eq!(s.inversion_totals.count, 0);
}

/// Medium is interrupted mid-burst and resumes: still one episode, spanning
/// both slices. A second waiter on the same mutex overlaps the first; before
/// it blocks, its own run (priority 25) already inverts high's wait.
#[test]
fn merges_slices_and_reports_overlapping_waiters() {
    let events = vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(100, 0, PID, 2, Ready, 10),
        thread(100, 0, PID, 4, Running, 30),
        lock(110, 0, 2),
        thread(120, 0, PID, 4, Mutex, 30),
        thread(120, 0, PID, 5, Running, 25),
        lock(130, 0, 2),
        thread(140, 0, PID, 5, Mutex, 25),
        thread(140, 0, PID, 3, Running, 20),
        thread(1000, 0, PID, 3, Ready, 20),
        thread(1010, 0, PID, 3, Running, 20),
        thread(3000, 0, PID, 3, NanoSleep, 20),
        thread(3000, 0, PID, 2, Running, 10),
        thread(3100, 0, PID, 4, Ready, 30),
        thread(3100, 0, PID, 4, Running, 30),
        thread(3200, 0, PID, 5, Ready, 25),
    ];
    let s = run(events, 0);
    assert_eq!(s.inversions.len(), 2, "{:?}", s.inversions);
    let high = s.inversions.iter().find(|i| i.waiter.tid == 4).unwrap();
    let mid = s.inversions.iter().find(|i| i.waiter.tid == 5).unwrap();
    assert_eq!((high.start_ns, high.duration_ns), (120_000, 2_880_000));
    assert_eq!((mid.start_ns, mid.duration_ns), (140_000, 2_860_000));
    assert_eq!((high.medium, mid.medium), (prio(3, 20), prio(3, 20)));
    assert_eq!(s.inversion_totals.total_ns, 2_880_000 + 2_860_000);
}

/// With inheritance the owner runs at the waiter's priority: a boost, and
/// medium no longer sits between owner and waiter.
#[test]
fn boost_explains_a_fixed_run() {
    let events = vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(100, 0, PID, 2, Ready, 10),
        thread(100, 0, PID, 4, Running, 30),
        lock(110, 0, 2),
        thread(120, 0, PID, 4, Mutex, 30),
        thread(120, 0, PID, 2, Running, 30),
        thread(300, 0, PID, 3, Ready, 20),
        thread(2120, 0, PID, 4, Ready, 30),
        thread(2120, 0, PID, 2, Ready, 10),
        thread(2130, 0, PID, 4, Running, 30),
    ];
    let s = run(events, 0);
    assert!(s.inversions.is_empty());
    assert_eq!(s.boosts.len(), 1);
    let boost = &s.boosts[0];
    assert_eq!((boost.owner, boost.from_priority), (prio(2, 30), 10));
    assert_eq!(
        (boost.waiter, boost.sync_p, boost.time_ns),
        (prio(4, 30), MUTEX, 120_000)
    );
}

#[test]
fn wakeup_latency_counts_wakes_not_preemptions() {
    let events = vec![
        thread(0, 0, PID, 4, NanoSleep, 30),
        thread(1000, 0, PID, 4, Ready, 30),
        thread(1050, 0, PID, 4, Running, 30),
        // preempted: READY straight from RUNNING is not a wakeup
        thread(1100, 0, PID, 4, Ready, 30),
        thread(9000, 0, PID, 4, Running, 30),
    ];
    let s = run(events, 0);
    let t = s.threads.iter().find(|t| t.tid == 4).unwrap();
    let wakeup = t.wakeup.as_ref().unwrap();
    assert_eq!(wakeup.count, 1);
    assert!(wakeup.max_ns.abs_diff(50_000) <= 500, "{wakeup:?}");
}

#[test]
fn marker_stats_and_run_marker_selection() {
    let start = UserData::Text("ichnos-demo mode=bad period_us=10000 deadline_us=5000".into());
    let mut events = vec![
        at(
            0,
            1,
            Class::ProcessThread,
            0,
            EventKind::Process(ProcessEvent::CreateName {
                ppid: 1,
                pid: PID,
                name: "ichnos-demo".into(),
            }),
        ),
        thread(1, 1, 99, 1, Running, 10),
        user(2, 1, 3, UserData::Text("other code".into())),
        thread(5, 1, PID, 1, Running, 10),
        user(6, 1, 1, start),
        thread(10, 0, PID, 4, Running, 30),
    ];
    for (seq, (wake, response)) in [(100, 300), (200, 6000), (50, 400)].iter().enumerate() {
        let us = 100 + seq as u64 * 10_000;
        events.push(user(us, 0, 10, UserData::Pair(seq as u32, *wake)));
        events.push(user(us + 1, 0, 20, UserData::Pair(2, seq as u32)));
        events.push(user(
            us + 1 + seq as u64 * 100,
            0,
            21,
            UserData::Pair(2, seq as u32),
        ));
        events.push(user(us + 2, 0, 11, UserData::Pair(seq as u32, *response)));
        if *response > 5000 {
            events.push(user(us + 3, 0, 12, UserData::Pair(seq as u32, *response)));
        }
    }
    // another program's markers must not count
    events.push(thread(40_000, 0, 99, 1, Running, 10));
    events.push(user(40_001, 0, 12, UserData::Pair(9, 9000)));
    let config = Config::new(Scope::RunMarker, 0);
    let s = analyze(&header(), events, &config).unwrap();
    let process = s.process.as_ref().unwrap();
    assert_eq!(
        (process.pid, process.name.as_deref()),
        (PID, Some("ichnos-demo"))
    );
    assert!(s.run_start.as_deref().unwrap().contains("mode=bad"));
    assert_eq!((s.markers.loops, s.markers.deadline_misses), (3, 1));
    let response = s.markers.response.as_ref().unwrap();
    assert_eq!(response.count, 3);
    assert!(response.max_ns.abs_diff(6_000_000) <= 6_000, "{response:?}");
    assert!(response.min_ns.abs_diff(300_000) <= 300, "{response:?}");
    let wake = s.markers.wake_latency.as_ref().unwrap();
    assert!(wake.max_ns.abs_diff(200_000) <= 200, "{wake:?}");
    let lock_wait = s.markers.lock_wait.as_ref().unwrap();
    assert!(lock_wait.max_ns.abs_diff(200_000) <= 200, "{lock_wait:?}");
    assert!(s.threads.iter().all(|t| t.pid == PID), "{:?}", s.threads);
}

#[test]
fn run_marker_scope_fails_loudly_without_marker() {
    let config = Config::default();
    let err = analyze(&header(), classic_inversion(), &config).unwrap_err();
    assert_eq!(err, AnalysisError::NoRunMarker { code: 1 });
}

#[test]
fn a_workload_with_its_own_marker_codes_supplies_its_schema() {
    let markers = MarkerSchema {
        run_start: 7,
        deadline_miss: 8,
        ..MarkerSchema::DEMO
    };
    let mut events = classic_inversion();
    events.push(thread(6000, 0, PID, 1, Running, 10));
    events.push(user(6001, 0, 7, UserData::Text("other workload".into())));
    events.push(user(6002, 0, 8, UserData::Pair(1, 1)));
    events.push(user(6003, 0, 12, UserData::Pair(1, 1)));
    let config = Config {
        markers,
        ..Config::new(Scope::RunMarker, 0)
    };
    let s = analyze(&header(), events.clone(), &config).unwrap();
    assert_eq!(s.run_start.as_deref(), Some("other workload"));
    assert_eq!(s.markers.deadline_misses, 1);
    let err = analyze(&header(), events, &Config::default()).unwrap_err();
    assert_eq!(err, AnalysisError::NoRunMarker { code: 1 });
}

#[test]
fn all_scope_keeps_every_process() {
    let mut events = classic_inversion();
    events.push(thread(6000, 1, 99, 1, Running, 10));
    let config = Config::new(Scope::All, 0);
    let s = analyze(&header(), events, &config).unwrap();
    assert!(s.process.is_none());
    assert_eq!(s.inversions.len(), 1);
    assert!(s.threads.iter().any(|t| t.pid == 99));
    assert_eq!(
        (s.trace.events, s.trace.start_ns, s.trace.end_ns),
        (12, 0, 6_000_000)
    );
    assert_eq!(
        (s.trace.cpu_num, s.trace.cycles_per_sec),
        (2, 1_000_000_000)
    );
}
