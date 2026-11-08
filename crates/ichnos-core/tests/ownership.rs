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

//! Who a wait really depends on: a mutex passed on to another waiter, and
//! an owner that is itself blocked.

mod common;

use common::{lock, prio, run, thread, PID};
use ichnos_kev::{Event, ThreadState};
use ThreadState::{Mutex, NanoSleep, Ready, Running};

/// Owner 2 (prio 10) holds the mutex; 4 (`high`) and then 5 (`next`)
/// block on it. At 20 the owner unlocks and the mutex passes to 5.
fn handed_to_5(high: u32, next: u32) -> Vec<Event> {
    vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(10, 0, PID, 2, Ready, 10),
        thread(10, 0, PID, 4, Running, high),
        lock(11, 0, 2),
        thread(12, 0, PID, 4, Mutex, high),
        thread(12, 0, PID, 5, Running, next),
        lock(13, 0, 2),
        thread(14, 0, PID, 5, Mutex, next),
        thread(14, 0, PID, 2, Running, 10),
        thread(20, 0, PID, 5, Ready, next),
        thread(20, 0, PID, 2, Ready, 10),
    ]
}

#[test]
fn owner_that_handed_the_mutex_on_is_not_blamed() {
    let mut ev = handed_to_5(25, 30);
    ev.extend([
        thread(20, 0, PID, 5, Running, 30),
        // 5 holds the mutex and sleeps; 2 is Ready but owns nothing now
        thread(30, 0, PID, 5, NanoSleep, 30),
        thread(30, 0, PID, 3, Running, 20),
        thread(5030, 0, PID, 3, NanoSleep, 20),
    ]);
    let s = run(ev, 0);
    assert!(s.inversions.is_empty(), "{:?}", s.inversions);
}

#[test]
fn wait_is_judged_against_the_new_owner() {
    let mut ev = handed_to_5(30, 15);
    ev.extend([
        thread(20, 0, PID, 9, Running, 40),
        thread(20, 1, PID, 3, Running, 20),
        thread(5020, 1, PID, 3, NanoSleep, 20),
    ]);
    let s = run(ev, 0);
    assert_eq!(s.inversions.len(), 1, "{:?}", s.inversions);
    let inv = &s.inversions[0];
    assert_eq!((inv.owner, inv.waiter), (prio(5, 15), prio(4, 30)));
    assert_eq!(inv.medium, prio(3, 20));
    // 5 itself ran 12..14 between 2 and 4, so the episode starts there
    assert_eq!((inv.start_ns, inv.duration_ns), (12_000, 5_008_000));
}
