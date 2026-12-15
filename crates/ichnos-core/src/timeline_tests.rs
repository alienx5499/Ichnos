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
use ichnos_kev::{Class, Timestamp};
use ThreadState::{Dead, Ready, Running};

fn state(tl: &mut Timeline, pid: u32, tid: u32, state: ThreadState) {
    let kind = EventKind::Thread(ThreadEvent {
        state,
        pid,
        tid,
        sched: None,
    });
    tl.apply(&Event {
        cpu: 0,
        time: Timestamp { cycles: 0, ns: 0 },
        class: Class::ProcessThread,
        code: 0,
        injected: false,
        kind,
        offset: 0,
    });
}

/// What the indexes must answer, worked out from every thread seen.
fn live_threads_scan(tl: &Timeline, pid: u32) -> Vec<ThreadKey> {
    let mut keys: Vec<ThreadKey> = tl
        .threads()
        .filter(|(k, t)| k.pid == pid && t.is_live())
        .map(|(k, _)| *k)
        .collect();
    keys.sort();
    keys
}

fn live_pids_with_index(tl: &Timeline, index: u32) -> Vec<u32> {
    let live = tl
        .threads()
        .filter(|(k, t)| k.pid & 0xfff == index && t.is_live());
    live.map(|(k, _)| k.pid).collect()
}

#[test]
fn key_and_priority_round_trip() {
    let key = ThreadKey { pid: 7, tid: 3 };
    let t = key.at(20);
    assert_eq!(
        t,
        ThreadPrio {
            pid: 7,
            tid: 3,
            priority: 20
        }
    );
    assert_eq!(t.key(), key);
}

#[test]
fn live_threads_are_in_tid_order_and_skip_the_dead() {
    let mut tl = Timeline::default();
    for tid in [5, 1, 3] {
        state(&mut tl, 7, tid, Ready);
    }
    state(&mut tl, 8, 2, Running);
    state(&mut tl, 7, 3, Dead);
    let key = |tid| ThreadKey { pid: 7, tid };
    assert_eq!(tl.live_threads(7), [key(1), key(5)]);
    // a tid reused after its thread died is live again
    state(&mut tl, 7, 3, Running);
    assert_eq!(tl.live_threads(7), [key(1), key(3), key(5)]);
    assert!(tl.live_threads(9).is_empty());
}

#[test]
fn a_pid_index_names_its_live_process_through_reuse() {
    let mut tl = Timeline::default();
    let (old, new) = (0x1_005, 0x2_005);
    assert_eq!(tl.live_pid_with_index(5), None);
    state(&mut tl, old, 1, Running);
    state(&mut tl, old, 2, Ready);
    assert_eq!(tl.live_pid_with_index(5), Some(old));
    // the process destroyed: all its threads dead, as the analyzer marks them
    state(&mut tl, old, 1, Dead);
    assert_eq!(tl.live_pid_with_index(5), Some(old));
    state(&mut tl, old, 2, Dead);
    assert_eq!(tl.live_pid_with_index(5), None);
    // the index reused by a new process
    state(&mut tl, new, 1, Running);
    assert_eq!(tl.live_pid_with_index(5), Some(new));
    assert_eq!(tl.live_pid_with_index(6), None);
}

#[test]
fn a_shared_index_falls_back_to_the_other_live_pid() {
    let mut tl = Timeline::default();
    let (a, b) = (0x1_005, 0x2_005);
    state(&mut tl, a, 1, Running);
    state(&mut tl, b, 1, Running);
    assert!([Some(a), Some(b)].contains(&tl.live_pid_with_index(5)));
    state(&mut tl, a, 1, Dead);
    assert_eq!(tl.live_pid_with_index(5), Some(b));
    state(&mut tl, a, 1, Running);
    state(&mut tl, b, 1, Dead);
    assert_eq!(tl.live_pid_with_index(5), Some(a));
}

/// Pseudo-random thread events over a few pids sharing indexes: the indexes
/// answer what a scan of every thread would.
#[test]
fn indexes_match_a_scan_of_every_thread() {
    let mut tl = Timeline::default();
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let states = [
        Running,
        Ready,
        Dead,
        ThreadState::Destroy,
        ThreadState::Mutex,
    ];
    for _ in 0..4000 {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let r = (seed >> 33) as u32;
        let pid = ((r % 4 + 1) << 12) | ((r >> 2) % 3);
        state(
            &mut tl,
            pid,
            (r >> 4) % 5,
            states[(r >> 8) as usize % states.len()],
        );
        for index in 0..3 {
            let live = live_pids_with_index(&tl, index);
            let got = tl.live_pid_with_index(index);
            assert_eq!(got.is_some(), !live.is_empty(), "index {index}");
            assert!(got.is_none_or(|p| live.contains(&p)), "index {index}");
        }
        assert_eq!(tl.live_threads(pid), live_threads_scan(&tl, pid));
    }
}

#[test]
fn a_thread_leaving_running_frees_its_cpu_and_others_keep_theirs() {
    let mut tl = Timeline::default();
    let (a, b) = (ThreadKey { pid: 1, tid: 1 }, ThreadKey { pid: 2, tid: 1 });
    state(&mut tl, 2, 1, Ready);
    state(&mut tl, 1, 1, Running);
    assert_eq!(tl.running_on(0), Some(a));
    state(&mut tl, 1, 1, Ready);
    assert_eq!(tl.running_on(0), None);
    state(&mut tl, 2, 1, Running);
    state(&mut tl, 1, 1, Dead);
    assert_eq!(tl.running_on(0), Some(b));
}
