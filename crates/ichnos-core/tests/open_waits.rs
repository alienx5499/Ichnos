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

//! Waits the trace saw only part of: begun before its first event, or still
//! open at its last, are marked so a report does not call them latencies.

mod common;

use common::{run, sem_wait, thread, PID, SEM};
use ichnos_core::WaitRecord;
use ichnos_kev::ThreadState::{Create, NanoSleep, Ready, Running, Sem};

fn worst_sem(events: Vec<ichnos_kev::Event>) -> WaitRecord {
    run(events, 0).waits.semaphore.worst.unwrap()
}

#[test]
fn wait_seen_whole_is_not_open() {
    let w = worst_sem(vec![
        thread(0, 0, PID, 4, Running, 10),
        sem_wait(10, 0, SEM),
        thread(20, 0, PID, 4, Sem, 10),
        thread(500, 0, PID, 4, Ready, 10),
        thread(900, 1, PID, 9, NanoSleep, 10),
    ]);
    assert_eq!(
        (w.open_at_start, w.open_at_end, w.is_open()),
        (false, false, false)
    );
}

#[test]
fn wait_blocked_after_creation_is_open_at_start() {
    // the trace's initial dump: THCREATE, then the state the thread is in
    let w = worst_sem(vec![
        thread(0, 0, PID, 4, Create, 10),
        thread(1, 0, PID, 4, Sem, 10),
        thread(500, 0, PID, 4, Ready, 10),
        thread(900, 1, PID, 9, NanoSleep, 10),
    ]);
    assert!(w.open_at_start && !w.open_at_end, "{w:?}");
}

#[test]
fn parked_thread_is_open_at_both_ends() {
    let w = worst_sem(vec![
        thread(1, 0, PID, 4, Sem, 10),
        thread(900, 1, PID, 9, NanoSleep, 10),
    ]);
    assert!(w.open_at_start && w.open_at_end, "{w:?}");
    assert_eq!(w.duration_ns, 899_000);
}

#[test]
fn wait_open_at_end_only() {
    let w = worst_sem(vec![
        thread(0, 0, PID, 4, Running, 10),
        thread(20, 0, PID, 4, Sem, 10),
        thread(900, 1, PID, 9, NanoSleep, 10),
    ]);
    assert!(!w.open_at_start && w.open_at_end, "{w:?}");
}
