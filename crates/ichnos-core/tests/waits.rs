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

//! Mutex waits the trace cannot tie to a lock call stay unresolved: counted,
//! never guessed into an inversion.

mod common;

use common::{lock, lock_exit, run, thread, PID};
use ichnos_core::{Summary, SCHEMA_VERSION};
use ichnos_kev::{Event, ThreadState};
use ThreadState::{Condvar, MuonMutex, Mutex, NanoSleep, Ready, Running};

/// High tid 4 blocks at 5000 with no lock call of its own; `between` runs
/// after its earlier lock call at 110 (owner tid 2, Ready, prio 10).
fn late_block(between: &[Event]) -> Summary {
    let mut ev = vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(100, 0, PID, 2, Ready, 10),
        thread(100, 0, PID, 4, Running, 30),
        lock(110, 0, 2),
    ];
    ev.extend_from_slice(between);
    ev.extend([
        thread(5000, 0, PID, 4, Mutex, 30),
        thread(5000, 0, PID, 3, Running, 20),
        thread(9000, 0, PID, 3, NanoSleep, 20),
    ]);
    run(ev, 0)
}

fn assert_unresolved(s: &Summary) {
    assert!(s.inversions.is_empty(), "{:?}", s.inversions);
    assert_eq!(s.unresolved_mutex_waits, 1);
    assert_eq!(s.waits.mutex.count, 1);
    assert_eq!(s.waits.mutex.worst.as_ref().unwrap().sync_p, None);
}

#[test]
fn lock_call_that_returned_is_not_reused() {
    assert_unresolved(&late_block(&[lock_exit(112, 0)]));
}

#[test]
fn lock_call_is_dropped_when_another_thread_runs_on_its_cpu() {
    assert_unresolved(&late_block(&[
        thread(200, 0, PID, 5, Running, 15),
        thread(300, 0, PID, 4, Running, 30),
    ]));
}

#[test]
fn lock_call_is_dropped_when_its_caller_stops_running() {
    assert_unresolved(&late_block(&[
        thread(200, 0, PID, 4, Ready, 30),
        thread(300, 0, PID, 4, Running, 30),
    ]));
}

#[test]
fn another_threads_event_keeps_the_lock_call() {
    // the owner's priority event lands on the caller's CPU before the block
    let mut ev = vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(100, 0, PID, 2, Ready, 10),
        thread(100, 0, PID, 4, Running, 30),
        lock(110, 0, 2),
        thread(115, 0, PID, 2, Ready, 10),
        thread(120, 0, PID, 4, Mutex, 30),
    ];
    ev.push(thread(120, 0, PID, 3, Running, 20));
    ev.push(thread(5120, 0, PID, 3, NanoSleep, 20));
    let s = run(ev, 0);
    assert_eq!(s.inversions.len(), 1, "{:?}", s.inversions);
    assert_eq!(s.unresolved_mutex_waits, 0);
}

#[test]
fn mutex_wait_without_lock_call_is_unresolved() {
    let ev = vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(100, 0, PID, 2, Ready, 10),
        thread(100, 0, PID, 4, Running, 30),
        thread(120, 0, PID, 4, Mutex, 30),
        thread(120, 0, PID, 3, Running, 20),
        thread(5120, 0, PID, 3, NanoSleep, 20),
    ];
    assert_unresolved(&run(ev, 0));
}

#[test]
fn owner_never_seen_is_unresolved() {
    let ev = vec![
        thread(100, 0, PID, 4, Running, 30),
        lock(110, 0, 8),
        thread(120, 0, PID, 4, Mutex, 30),
        thread(120, 0, PID, 3, Running, 20),
        thread(5120, 0, PID, 3, NanoSleep, 20),
    ];
    let s = run(ev, 0);
    assert!(s.inversions.is_empty(), "{:?}", s.inversions);
    assert_eq!(s.unresolved_mutex_waits, 1);
}

/// Signalled while the mutex is held, the kernel moves the condvar waiter
/// onto the mutex itself: no lock call, yet nothing is missing from the trace.
#[test]
fn condvar_requeue_is_counted_apart_from_unresolved_waits() {
    let ev = vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(5, 1, PID, 4, Condvar, 30),
        thread(10, 0, PID, 4, Mutex, 30),
        thread(20, 0, PID, 4, Ready, 30),
    ];
    let s = run(ev, 0);
    assert_eq!((s.unresolved_mutex_waits, s.condvar_requeues), (0, 1));
    assert_eq!(s.waits.mutex.count, 1);
    assert!(s.inversions.is_empty(), "{:?}", s.inversions);
}

#[test]
fn summaries_without_new_fields_still_load() {
    let s = late_block(&[]);
    assert_eq!(s.schema_version, SCHEMA_VERSION);
    let mut json = serde_json::to_value(&s).unwrap();
    let map = json.as_object_mut().unwrap();
    map.remove("unresolved_mutex_waits");
    map.remove("schema_version");
    map.remove("condvar_requeues");
    for inv in map["inversions"].as_array_mut().unwrap() {
        inv.as_object_mut().unwrap().remove("medium_ns");
    }
    let old: Summary = serde_json::from_value(json).unwrap();
    assert_eq!((old.unresolved_mutex_waits, old.schema_version), (0, 0));
    assert_eq!(old.condvar_requeues, 0);
    assert_eq!(old.inversions.len(), s.inversions.len());
}

/// A kernel-internal mutex (MUON_MUTEX, entered inside calls such as
/// MsgReceive) has no address or owner in any capture mode: it is a mutex
/// wait, but not one the gate should call unresolved.
#[test]
fn kernel_internal_mutex_wait_is_not_unresolved() {
    let s = run(
        vec![
            thread(0, 0, PID, 4, Running, 21),
            thread(1000, 0, PID, 4, MuonMutex, 21),
            thread(1000, 0, PID, 3, Running, 21),
            thread(2000, 0, PID, 4, Ready, 21),
        ],
        0,
    );
    assert_eq!(s.waits.mutex.count, 1);
    assert_eq!(s.unresolved_mutex_waits, 0);
}
