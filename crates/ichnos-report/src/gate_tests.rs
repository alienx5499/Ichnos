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
use ichnos_core::UnjudgedWaits;

#[test]
fn unjudged_waits_message() {
    let detail = Detail::Waits {
        runs: 3,
        runs_with: 2,
        unresolved: 3,
        known: UnjudgedWaits::default(),
    };
    assert_eq!(
        message(&detail),
        "2 of 3 run(s) have 3 mutex wait(s) with no thread priorities in the trace; record with tracelogger -w so waits carry the mutex, owner and priorities"
    );
    let detail = Detail::Waits {
        runs: 2,
        runs_with: 0,
        unresolved: 0,
        known: UnjudgedWaits::default(),
    };
    assert_eq!(message(&detail), "every mutex wait judged in 2 run(s)");
}

#[test]
fn known_causes_pass_and_are_named() {
    let known = UnjudgedWaits {
        owner_releasing: 3,
        kernel_moved: 2,
        ..UnjudgedWaits::default()
    };
    let detail = Detail::Waits {
        runs: 2,
        runs_with: 0,
        unresolved: 0,
        known,
    };
    assert_eq!(
        message(&detail),
        "no mutex wait left unjudged for a fixable reason in 2 run(s); 5 could not be judged for a known reason: 3 owner releasing the mutex as the lock call read it, 2 moved onto the mutex by the kernel with no lock call"
    );
}

#[test]
fn sem_stall_message_says_no_inheritance_applies() {
    let prio = |tid, priority| ichnos_core::ThreadPrio {
        pid: 1,
        tid,
        priority,
    };
    let stall = ichnos_core::SemStall {
        sync_p: None,
        waiter: prio(4, 30),
        medium: prio(3, 20),
        likely_holder: None,
        start_ns: 0,
        duration_ns: 2_000_000,
        cpu: 0,
    };
    let detail = Detail::SemStalls {
        runs: 1,
        runs_with: 1,
        worst: Some(stall),
    };
    let text = message(&detail);
    assert!(
        text.contains(
            "worst 2.00 ms: waiter tid 4 prio 30 on semaphore (unknown) while tid 3 prio 20 ran;"
        ),
        "{text}"
    );
    assert!(
        text.contains("no owner, so no priority inheritance applies; a mutex with PTHREAD_PRIO_INHERIT would bound the wait"),
        "{text}"
    );
}
