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

//! Edge cases of the inversion rule: owner state, SMP, ties, several
//! mediums, and waits the trace cannot resolve.

mod common;

use common::{lock, prio, run, thread, PID};
use ichnos_core::ThreadPrio;
use ichnos_kev::{Event, ThreadState};
use ThreadState::{Mutex, NanoSleep, Ready, Running};

/// Owner tid 2 (prio 10) Ready on CPU 0, high tid 4 (prio 30) blocks at 120.
fn blocked_high() -> Vec<Event> {
    vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(100, 0, PID, 2, Ready, 10),
        thread(100, 0, PID, 4, Running, 30),
        lock(110, 0, 2),
        thread(120, 0, PID, 4, Mutex, 30),
    ]
}

/// `blocked_high` plus one medium run 120..5120 on CPU 0.
fn with_medium(pid: u32, tid: u32, priority: u32) -> Vec<Event> {
    let mut ev = blocked_high();
    ev.push(thread(120, 0, pid, tid, Running, priority));
    ev.push(thread(5120, 0, pid, tid, NanoSleep, priority));
    ev
}

#[test]
fn owner_asleep_is_not_inverted() {
    let ev = vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(100, 0, PID, 2, NanoSleep, 10),
        thread(100, 0, PID, 4, Running, 30),
        lock(110, 0, 2),
        thread(120, 0, PID, 4, Mutex, 30),
        thread(120, 0, PID, 3, Running, 20),
        thread(5120, 0, PID, 3, NanoSleep, 20),
    ];
    let s = run(ev, 0);
    assert!(s.inversions.is_empty(), "{:?}", s.inversions);
}

#[test]
fn medium_on_another_cpu_counts_while_owner_ready() {
    let mut ev = blocked_high();
    ev.push(thread(120, 0, PID, 9, Running, 40)); // unrelated, above the waiter
    ev.push(thread(120, 1, PID, 3, Running, 20));
    ev.push(thread(5120, 1, PID, 3, NanoSleep, 20));
    let s = run(ev, 0);
    assert_eq!(s.inversions.len(), 1, "{:?}", s.inversions);
    let inv = &s.inversions[0];
    assert_eq!((inv.medium, inv.cpu), (prio(3, 20), 1));
    assert_eq!((inv.start_ns, inv.duration_ns), (120_000, 5_000_000));
}

#[test]
fn owner_running_elsewhere_ends_the_inversion() {
    let mut ev = with_medium(PID, 3, 20);
    ev.insert(6, thread(3000, 1, PID, 2, Running, 10));
    let s = run(ev, 0);
    assert_eq!(s.inversions.len(), 1, "{:?}", s.inversions);
    let inv = &s.inversions[0];
    assert_eq!(
        (inv.start_ns, inv.duration_ns, inv.cpu),
        (120_000, 2_880_000, 0)
    );
}

#[test]
fn owner_turning_ready_mid_slice_starts_the_inversion() {
    let ev = vec![
        thread(0, 1, PID, 2, Running, 10),
        thread(100, 0, PID, 4, Running, 30),
        lock(110, 0, 2),
        thread(120, 0, PID, 4, Mutex, 30),
        thread(120, 0, PID, 3, Running, 20),
        // preempted on CPU 1 by a thread above the waiter
        thread(2000, 1, PID, 2, Ready, 10),
        thread(2000, 1, PID, 9, Running, 40),
        thread(5120, 0, PID, 3, NanoSleep, 20),
    ];
    let s = run(ev, 0);
    assert_eq!(s.inversions.len(), 1, "{:?}", s.inversions);
    let inv = &s.inversions[0];
    assert_eq!((inv.start_ns, inv.duration_ns), (2_000_000, 3_120_000));
}

/// The waiter leaves CPU 0 free and the owner is dispatched there 1 us
/// later; a medium on CPU 1 in that gap is not an inversion.
#[test]
fn owner_awaiting_dispatch_on_a_free_cpu_is_not_inverted() {
    let mut ev = blocked_high();
    ev.insert(0, thread(0, 1, PID, 3, Running, 20));
    ev.extend([
        thread(121, 0, PID, 2, Running, 10),
        thread(5120, 1, PID, 3, NanoSleep, 20),
    ]);
    let s = run(ev, 0);
    assert!(s.inversions.is_empty(), "{:?}", s.inversions);
}

/// 3 CPUs: the owner's last CPU 0 is taken by a thread above it, CPU 1 runs
/// the idle thread and the medium runs on CPU 2.
fn idle_cpu_1(owner_ran_on_1: bool) -> Vec<Event> {
    let mut ev = blocked_high();
    if owner_ran_on_1 {
        ev.insert(0, thread(0, 1, PID, 2, Running, 10));
    }
    ev.extend([
        thread(120, 0, PID, 9, Running, 40),
        thread(120, 1, 1, 1, Running, 0),
        thread(120, 2, PID, 3, Running, 20),
        thread(5120, 2, PID, 3, NanoSleep, 20),
    ]);
    ev
}

#[test]
fn idle_cpu_the_owner_has_run_on_is_not_inverted() {
    let s = run(idle_cpu_1(true), 0);
    assert!(s.inversions.is_empty(), "{:?}", s.inversions);
}

/// No runmask in the trace: an owner never seen on the idle CPU is taken as
/// kept off it, as a workload pinned to one CPU is.
#[test]
fn idle_cpu_the_owner_never_ran_on_does_not_clear_it() {
    let s = run(idle_cpu_1(false), 0);
    assert_eq!(s.inversions.len(), 1, "{:?}", s.inversions);
    assert_eq!(
        (s.inversions[0].medium, s.inversions[0].cpu),
        (prio(3, 20), 2)
    );
}

#[test]
fn owner_raised_mid_slice_ends_the_inversion() {
    let mut ev = with_medium(PID, 3, 20);
    ev.insert(6, thread(2000, 0, PID, 2, Ready, 25));
    let s = run(ev, 0);
    assert_eq!(s.inversions.len(), 1, "{:?}", s.inversions);
    let inv = &s.inversions[0];
    assert_eq!((inv.start_ns, inv.duration_ns), (120_000, 1_880_000));
    assert_eq!(inv.owner, prio(2, 10));
}

#[test]
fn relogged_mutex_state_keeps_the_wait() {
    let mut ev = with_medium(PID, 3, 20);
    ev.insert(6, thread(1000, 0, PID, 4, Mutex, 30));
    let s = run(ev, 0);
    assert_eq!(s.inversions.len(), 1, "{:?}", s.inversions);
    assert_eq!(s.inversions[0].duration_ns, 5_000_000);
    // still blocked at the end of the trace: closed there, counted once
    assert_eq!(s.waits.mutex.count, 1);
    let worst = s.waits.mutex.worst.as_ref().unwrap();
    assert_eq!((worst.start_ns, worst.duration_ns), (120_000, 5_000_000));
    assert_eq!(worst.sync_p, Some(common::MUTEX));
    assert_eq!(s.unresolved_mutex_waits, 0);
}

#[test]
fn priority_ties_and_higher_mediums_are_not_inversions() {
    for medium in [10, 30, 40] {
        let s = run(with_medium(PID, 3, medium), 0);
        assert!(s.inversions.is_empty(), "prio {medium}: {:?}", s.inversions);
    }
    assert_eq!(run(with_medium(PID, 3, 20), 0).inversions.len(), 1);
}

#[test]
fn longest_of_several_mediums_is_named() {
    let mut ev = blocked_high();
    ev.push(thread(120, 0, PID, 3, Running, 20));
    ev.push(thread(1120, 0, PID, 6, Running, 25));
    ev.push(thread(4120, 0, PID, 6, NanoSleep, 25));
    let s = run(ev, 0);
    assert_eq!(s.inversions.len(), 1, "{:?}", s.inversions);
    let inv = &s.inversions[0];
    assert_eq!(inv.medium, prio(6, 25));
    assert_eq!((inv.duration_ns, inv.medium_ns), (4_000_000, 4_000_000));
}

#[test]
fn medium_from_another_process_counts() {
    let s = run(with_medium(99, 1, 20), 0);
    assert_eq!(s.inversions.len(), 1, "{:?}", s.inversions);
    let medium = ThreadPrio {
        pid: 99,
        tid: 1,
        priority: 20,
    };
    assert_eq!(s.inversions[0].medium, medium);
    assert_eq!(s.inversions[0].medium_ns, 5_000_000);
}

#[test]
fn boosts_come_out_in_a_fixed_order() {
    for _ in 0..50 {
        let mut ev = blocked_high();
        ev.extend([
            thread(120, 0, PID, 5, Running, 30),
            lock(130, 0, 2),
            thread(140, 0, PID, 5, Mutex, 30),
            thread(140, 0, PID, 2, Running, 30),
        ]);
        let s = run(ev, 0);
        let waiters: Vec<u32> = s.boosts.iter().map(|b| b.waiter.tid).collect();
        assert_eq!(waiters, [4, 5]);
    }
}

/// The waiter's priority changes while blocked; the owner then runs at
/// `owner_prio`.
fn boosts_after_waiter_change(waiter_prio: u32, owner_prio: u32) -> Vec<ichnos_core::Boost> {
    let mut ev = blocked_high();
    ev.extend([
        thread(200, 0, PID, 4, Mutex, waiter_prio),
        thread(300, 0, PID, 2, Running, owner_prio),
    ]);
    run(ev, 0).boosts
}

#[test]
fn boost_is_judged_against_the_waiters_current_priority() {
    let boosts = boosts_after_waiter_change(20, 20);
    assert_eq!(boosts.len(), 1, "{boosts:?}");
    assert_eq!((boosts[0].owner, boosts[0].time_ns), (prio(2, 20), 300_000));
    let boosts = boosts_after_waiter_change(40, 30);
    assert!(boosts.is_empty(), "{boosts:?}");
}

#[test]
fn a_timestamp_going_back_does_not_count_time_twice() {
    let mut ev = with_medium(PID, 3, 20);
    // an unrelated thread's events, the second stamped before the first
    ev.insert(6, thread(4000, 1, 99, 1, Ready, 5));
    ev.insert(7, thread(3000, 1, 99, 1, NanoSleep, 5));
    let s = run(ev, 0);
    assert_eq!(s.inversions.len(), 1, "{:?}", s.inversions);
    let inv = &s.inversions[0];
    assert_eq!((inv.duration_ns, inv.medium_ns), (5_000_000, 5_000_000));
}
