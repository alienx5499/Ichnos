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

//! The semaphore stall rule: a lower thread runs on the waiter's CPUs while
//! a still lower thread of the waiter's process sits Ready.

mod common;

use common::{lock, prio, run, sem_wait, thread, PID, SEM};
use ichnos_core::SemStall;
use ichnos_kev::{Event, ThreadState};
use ThreadState::{Mutex, NanoSleep, Ready, Running, Sem};

/// Low tid 2 (prio 10) preempted on CPU 0, high tid 4 (prio 30) waits on
/// the semaphore from 120 us.
fn waiting_high() -> Vec<Event> {
    vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(100, 0, PID, 2, Ready, 10),
        thread(100, 0, PID, 4, Running, 30),
        sem_wait(110, 0, SEM),
        thread(120, 0, PID, 4, Sem, 30),
    ]
}

/// `waiting_high` plus `tid` at `priority` running 120..5120 on `cpu`, then
/// low runs and posts, and high wakes at 5300.
fn with_runner(pid: u32, tid: u32, priority: u32, cpu: u8) -> Vec<Event> {
    let mut ev = waiting_high();
    ev.push(thread(120, cpu, pid, tid, Running, priority));
    ev.push(thread(5120, cpu, pid, tid, NanoSleep, priority));
    ev.push(thread(5120, 0, PID, 2, Running, 10));
    ev.push(thread(5300, 0, PID, 4, Ready, 30));
    ev
}

fn stalls(ev: Vec<Event>, min_ns: u64) -> Vec<SemStall> {
    run(ev, min_ns).sem_stalls
}

#[test]
fn medium_running_while_holder_ready_is_a_stall() {
    let s = run(with_runner(PID, 3, 20, 0), 0);
    assert!(s.inversions.is_empty(), "{:?}", s.inversions);
    let want = SemStall {
        sync_p: Some(SEM),
        waiter: prio(4, 30),
        medium: prio(3, 20),
        likely_holder: Some(prio(2, 10)),
        start_ns: 120_000,
        duration_ns: 5_000_000,
        cpu: 0,
    };
    assert_eq!(s.sem_stalls, vec![want]);
}

#[test]
fn holder_running_is_no_stall() {
    // low runs its critical section; nothing lower is Ready
    let mut ev = waiting_high();
    ev.push(thread(120, 0, PID, 2, Running, 10));
    ev.push(thread(2120, 0, PID, 4, Ready, 30));
    assert!(stalls(ev, 0).is_empty());
}

#[test]
fn holder_asleep_is_no_stall() {
    let mut ev = with_runner(PID, 3, 20, 0);
    ev[1] = thread(100, 0, PID, 2, NanoSleep, 10);
    assert!(stalls(ev, 0).is_empty());
}

#[test]
fn runner_at_or_above_the_waiter_is_no_stall() {
    assert!(stalls(with_runner(PID, 3, 30, 0), 0).is_empty());
    assert!(stalls(with_runner(PID, 3, 40, 0), 0).is_empty());
}

#[test]
fn ready_thread_must_be_below_the_runner() {
    // the Ready low thread at 15 is above a runner at 12
    let mut ev = with_runner(PID, 3, 12, 0);
    ev[0] = thread(0, 0, PID, 2, Running, 15);
    ev[1] = thread(100, 0, PID, 2, Ready, 15);
    assert!(stalls(ev, 0).is_empty());
}

#[test]
fn only_cpus_the_process_used_count() {
    // CPU 1 never ran a thread of the process
    assert!(stalls(with_runner(PID + 1, 9, 20, 1), 0).is_empty());
    let mut ev = with_runner(PID + 1, 9, 20, 1);
    ev.insert(0, thread(0, 1, PID, 5, Running, 40));
    ev.insert(1, thread(50, 1, PID, 5, NanoSleep, 40));
    let found = stalls(ev, 0);
    assert_eq!(found.len(), 1, "{found:?}");
    let medium = found[0].medium;
    assert_eq!((medium.pid, medium.tid, found[0].cpu), (PID + 1, 9, 1));
}

#[test]
fn two_ready_candidates_name_no_holder() {
    let mut ev = with_runner(PID, 3, 20, 0);
    ev.insert(2, thread(100, 1, PID, 6, Ready, 5));
    let found = stalls(ev, 0);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].likely_holder, None);
}

#[test]
fn short_stalls_are_dropped_by_the_shared_threshold() {
    assert_eq!(stalls(with_runner(PID, 3, 20, 0), 5_000_000).len(), 1);
    assert!(stalls(with_runner(PID, 3, 20, 0), 5_000_001).is_empty());
}

#[test]
fn wait_without_the_kernel_call_has_no_address() {
    let mut ev = with_runner(PID, 3, 20, 0);
    ev.remove(3);
    let found = stalls(ev, 0);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].sync_p, None);
}

#[test]
fn mutex_waits_are_not_semaphore_stalls() {
    let mut ev = with_runner(PID, 3, 20, 0);
    ev[3] = lock(110, 0, 2);
    ev[4] = thread(120, 0, PID, 4, Mutex, 30);
    let s = run(ev, 0);
    assert!(s.sem_stalls.is_empty(), "{:?}", s.sem_stalls);
    assert_eq!(s.inversions.len(), 1);
}

#[test]
fn every_waiter_of_the_process_is_stalled_by_the_same_run() {
    // a second waiter, tid 7 at 25, blocks on CPU 1 before the runner starts
    let mut ev = with_runner(PID, 3, 20, 0);
    ev.insert(5, thread(100, 1, PID, 7, Running, 25));
    ev.insert(6, sem_wait(110, 1, SEM));
    ev.insert(7, thread(115, 1, PID, 7, Sem, 25));
    ev.push(thread(5300, 1, PID, 7, Ready, 25));
    let found = stalls(ev, 0);
    let who: Vec<_> = found
        .iter()
        .map(|s| (s.waiter, s.medium, s.likely_holder))
        .collect();
    let holder = Some(prio(2, 10));
    assert_eq!(
        who,
        [
            (prio(4, 30), prio(3, 20), holder),
            (prio(7, 25), prio(3, 20), holder)
        ]
    );
    let spans: Vec<_> = found.iter().map(|s| (s.start_ns, s.duration_ns)).collect();
    // tid 7 itself ran below tid 4 on CPU 1 from 100 us, so tid 4's stall starts there
    assert_eq!(spans, [(100_000, 5_020_000), (120_000, 5_000_000)]);
}

#[test]
fn single_holder_priority_update_keeps_holder_and_higher_ready_threads_are_ignored() {
    let mut ev = waiting_high();
    // tid 2's priority changes from 10 to 12 while still Ready, and tid 8 sits Ready above medium
    ev.push(thread(115, 1, PID, 8, Ready, 25));
    ev.push(thread(120, 0, PID, 3, Running, 20));
    ev.push(thread(200, 1, PID, 2, Ready, 12));
    ev.push(thread(5120, 0, PID, 3, NanoSleep, 20));
    ev.push(thread(5120, 0, PID, 2, Running, 12));
    ev.push(thread(5300, 0, PID, 4, Ready, 30));
    let found = stalls(ev, 0);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].likely_holder, Some(prio(2, 12)));
}

#[test]
fn runner_stalls_only_the_waiters_above_it() {
    // tid 5 (prio 40) also waits on the semaphore; the runner at 30 ties tid 4
    let mut ev = waiting_high();
    ev.extend([
        thread(110, 1, PID, 5, Running, 40),
        thread(115, 1, PID, 5, Sem, 40),
    ]);
    ev.extend(with_runner(PID, 3, 30, 0).split_off(5));
    let found = stalls(ev, 0);
    let waiters: Vec<_> = found.iter().map(|s| (s.waiter, s.medium)).collect();
    assert_eq!(waiters, [(prio(5, 40), prio(3, 30))], "{found:?}");
}
