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

use common::{lock, lock_on, lock_word, prio, run, thread, MUTEX, PID};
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

const M2: u64 = MUTEX + 0x40;

/// 4 (prio 30) waits on the mutex held by 2 (prio 10), which waits on M2
/// held by `owner`; medium 3 (prio 20) runs 14..5014.
fn chain_to(owner: u32) -> Vec<Event> {
    vec![
        thread(0, 0, PID, 6, Running, 5),
        thread(10, 0, PID, 6, Ready, 5),
        thread(10, 0, PID, 2, Running, 10),
        lock_on(11, 0, M2, owner),
        thread(12, 0, PID, 2, Mutex, 10),
        thread(12, 0, PID, 4, Running, 30),
        lock(13, 0, 2),
        thread(14, 0, PID, 4, Mutex, 30),
        thread(14, 0, PID, 3, Running, 20),
        thread(5014, 0, PID, 3, NanoSleep, 20),
    ]
}

#[test]
fn owner_blocked_on_another_mutex_is_followed_to_its_owner() {
    let s = run(chain_to(6), 0);
    assert_eq!(s.inversions.len(), 1, "{:?}", s.inversions);
    let inv = &s.inversions[0];
    assert_eq!((inv.owner, inv.chain_end), (prio(2, 10), Some(prio(6, 5))));
    assert_eq!((inv.waiter, inv.medium), (prio(4, 30), prio(3, 20)));
    assert_eq!(
        (inv.sync_p, inv.start_ns, inv.duration_ns),
        (MUTEX, 14_000, 5_000_000)
    );
}

#[test]
fn deadlocked_owners_are_not_an_inversion() {
    // 2 waits on M2 held by 4, which waits on the mutex 2 holds
    let mut ev = chain_to(4);
    ev.insert(0, thread(0, 1, PID, 4, Ready, 30));
    let s = run(ev, 0);
    assert!(s.inversions.is_empty(), "{:?}", s.inversions);
    assert_eq!(s.unresolved_mutex_waits, 0);
}

/// The owner word names a tid only, so the owner is looked up in the
/// waiter's process: a mutex shared with another process whose owner has
/// no namesake there stays unjudged rather than blaming a stranger.
#[test]
fn owner_in_another_process_is_unjudged() {
    let ev = vec![
        thread(0, 0, 99, 2, Running, 10),
        thread(100, 0, 99, 2, Ready, 10),
        thread(100, 0, PID, 4, Running, 30),
        lock(110, 0, 2),
        thread(120, 0, PID, 4, Mutex, 30),
        thread(120, 0, PID, 3, Running, 20),
        thread(5120, 0, PID, 3, NanoSleep, 20),
    ];
    let s = run(ev, 0);
    assert!(s.inversions.is_empty(), "{:?}", s.inversions);
    assert_eq!(s.unresolved_mutex_waits, 0);
    assert_eq!(s.unjudged_mutex_waits.owner_unseen, 1);
}

/// Seen on QEMU: procnto (pid 1) tid 31 at 30 blocked on a kernel mutex
/// whose owner word 0x2013_0001 names tid 1 of the process whose pid ends
/// in 0x013, not procnto's own tid 1 (its idle thread at priority 0).
#[test]
fn owner_word_names_the_owners_process() {
    let client = 0x36_a013;
    let ev = vec![
        thread(0, 1, 1, 1, Ready, 0),
        thread(0, 0, client, 1, Running, 30),
        thread(10, 0, client, 1, Ready, 30),
        thread(10, 0, 1, 31, Running, 30),
        lock_word(11, 0, 0xffff_ff80_83b7_3050, 0x2013_0001),
        thread(12, 0, 1, 31, Mutex, 30),
        thread(12, 0, 9, 1, Running, 10),
        thread(5000, 0, 9, 1, NanoSleep, 10),
    ];
    let config = ichnos_core::Config::new(ichnos_core::Scope::All, 0);
    let s = ichnos_core::analyze(&common::header(), ev, &config).unwrap();
    assert!(s.inversions.is_empty(), "{:?}", s.inversions);
    let worst = s.waits.mutex.worst.unwrap();
    assert_eq!(worst.owner.map(|o| o.pid), Some(client));
}
