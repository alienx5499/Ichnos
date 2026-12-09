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
use ThreadState::{Ready, Receive, Reply, Running, Send};

const PID: u32 = 7;
const CLIENT: ThreadKey = ThreadKey { pid: PID, tid: 4 };
const SERVER: ThreadKey = ThreadKey { pid: PID, tid: 2 };
const MEDIUM: ThreadKey = ThreadKey { pid: PID, tid: 3 };
const WIDE: u16 = 1 << 9;

fn at(f: &mut IpcFinder, key: ThreadKey, time_ns: u64, to: ThreadState, priority: u32) {
    let from = f.threads.get(&key).map(|s| s.0);
    let t = Transition {
        key,
        cpu: 0,
        time_ns,
        from,
        to,
        priority: Some(priority),
    };
    f.on_transition(&t);
}

fn call(f: &mut IpcFinder, time_ns: u64, number: u16, args: Vec<u32>, caller: ThreadKey) {
    let call = KernelCall::from_code(WIDE | number, args).unwrap();
    f.on_kernel_call(0, time_ns, &call, Some(caller));
}

/// The server receives on channel 1, the client sends on connection 5 and
/// the server picks the message up at `server_priority`; a medium at 20
/// then runs for 10 us before the server does.
fn exchange(f: &mut IpcFinder, t0: u64, server_priority: u32) {
    at(f, SERVER, t0, Running, 10);
    call(f, t0 + 1, 14, vec![1, 1, 0, 0], SERVER);
    at(f, SERVER, t0 + 2, Receive, 10);
    at(f, CLIENT, t0 + 3, Running, 30);
    call(f, t0 + 4, 11, vec![5, 1, 0, 0], CLIENT);
    at(f, SERVER, t0 + 5, Ready, server_priority);
    at(f, CLIENT, t0 + 6, Reply, 30);
    at(f, MEDIUM, t0 + 6, Running, 20);
    at(f, MEDIUM, t0 + 10_006, Ready, 20);
    at(f, SERVER, t0 + 10_006, Running, server_priority);
    at(f, CLIENT, t0 + 12_000, Ready, 30);
}

fn prio(key: ThreadKey, priority: u32) -> ThreadPrio {
    ThreadPrio {
        pid: key.pid,
        tid: key.tid,
        priority,
    }
}

#[test]
fn fixed_priority_server_preempted_by_medium_is_an_inversion() {
    let mut f = IpcFinder::new(0);
    exchange(&mut f, 0, 10);
    let out = f.finish(13_000);
    let want = IpcInversion {
        client: prio(CLIENT, 30),
        server: prio(SERVER, 10),
        medium: prio(MEDIUM, 20),
        chid: Some(1),
        coid: Some(5),
        start_ns: 6,
        duration_ns: 10_000,
        cpu: 0,
        medium_ns: 10_000,
    };
    assert_eq!(out.inversions, vec![want]);
    assert!(out.boosts.is_empty());
    assert_eq!(out.waits.get(&PID), Some(&1));
}

#[test]
fn inherited_priority_is_a_boost_not_an_inversion() {
    let mut f = IpcFinder::new(0);
    exchange(&mut f, 0, 30);
    let out = f.finish(13_000);
    assert!(out.inversions.is_empty(), "{:?}", out.inversions);
    assert_eq!(out.boosts.len(), 1);
    let boost = &out.boosts[0];
    assert_eq!((boost.server, boost.from_priority), (prio(SERVER, 30), 10));
    assert_eq!(
        (boost.client, boost.chid, boost.time_ns),
        (prio(CLIENT, 30), Some(1), 6)
    );
}

#[test]
fn send_blocked_client_waits_on_the_last_receiver() {
    let mut f = IpcFinder::new(0);
    exchange(&mut f, 0, 10);
    // the server, preempted by the woken client, has not received again
    at(&mut f, SERVER, 12_000, Ready, 10);
    at(&mut f, CLIENT, 12_001, Running, 30);
    call(&mut f, 12_002, 11, vec![5, 1, 0, 0], CLIENT);
    at(&mut f, CLIENT, 12_003, Send, 30);
    at(&mut f, MEDIUM, 12_003, Running, 20);
    at(&mut f, MEDIUM, 20_003, Ready, 20);
    at(&mut f, SERVER, 20_003, Running, 10);
    let out = f.finish(21_000);
    assert_eq!(out.inversions.len(), 2);
    let second = &out.inversions[1];
    assert_eq!(
        (second.server, second.medium),
        (prio(SERVER, 10), prio(MEDIUM, 20))
    );
    assert_eq!(
        (second.chid, second.start_ns, second.duration_ns),
        (Some(1), 12_003, 8_000)
    );
}

#[test]
fn short_waits_and_tied_or_unknown_servers_are_not_reported() {
    let mut f = IpcFinder::new(10_001);
    exchange(&mut f, 0, 10);
    assert!(f.finish(13_000).inversions.is_empty());
    // a medium tied with the server does not displace it by priority
    let mut f = IpcFinder::new(0);
    exchange(&mut f, 0, 20);
    assert!(f.finish(13_000).inversions.is_empty());
    // a client blocked with no send call seen names no server
    let mut f = IpcFinder::new(0);
    at(&mut f, SERVER, 0, Ready, 10);
    at(&mut f, CLIENT, 1, Reply, 30);
    at(&mut f, MEDIUM, 1, Running, 20);
    let out = f.finish(10_000);
    assert!(out.inversions.is_empty() && out.waits.is_empty());
}

#[test]
fn a_receive_exit_naming_the_client_names_the_server() {
    let mut f = IpcFinder::new(0);
    at(&mut f, SERVER, 0, Ready, 10);
    at(&mut f, CLIENT, 1, Running, 30);
    call(&mut f, 2, 11, vec![9, 1, 0, 0], CLIENT);
    at(&mut f, CLIENT, 3, Send, 30);
    at(&mut f, SERVER, 4, Running, 10);
    let mut words = vec![0; 20];
    (words[0], words[6], words[7], words[8], words[10]) = (0x3_0001, PID, 4, 2, 9);
    call(&mut f, 5, 0x80 | 14, words, SERVER);
    at(&mut f, MEDIUM, 6, Running, 20);
    at(&mut f, SERVER, 6, Ready, 10);
    at(&mut f, MEDIUM, 5_006, Ready, 20);
    let out = f.finish(6_000);
    assert_eq!(out.inversions.len(), 1);
    let found = &out.inversions[0];
    assert_eq!(
        (found.server, found.chid, found.coid),
        (prio(SERVER, 10), Some(2), Some(9))
    );
    assert_eq!(found.duration_ns, 5_000);
}

#[test]
fn a_receive_exit_naming_a_raised_server_is_a_boost_at_that_call() {
    let mut f = IpcFinder::new(0);
    at(&mut f, SERVER, 0, Running, 10);
    call(&mut f, 1, 14, vec![2, 1, 0, 0], SERVER);
    at(&mut f, SERVER, 2, Receive, 10);
    at(&mut f, CLIENT, 3, Running, 30);
    call(&mut f, 4, 11, vec![9, 1, 0, 0], CLIENT);
    at(&mut f, CLIENT, 5, Send, 30);
    // another thread's event ends the send, so no transition names the server
    at(&mut f, MEDIUM, 6, Running, 20);
    at(&mut f, SERVER, 7, Ready, 30);
    at(&mut f, SERVER, 8, Running, 30);
    assert!(f.out.boosts.is_empty());
    let mut words = vec![0; 20];
    (words[0], words[6], words[7], words[8], words[10]) = (0x3_0001, PID, 4, 2, 9);
    call(&mut f, 9, 0x80 | 14, words, SERVER);
    let out = f.finish(10);
    assert_eq!(out.boosts.len(), 1, "{:?}", out.boosts);
    let boost = &out.boosts[0];
    assert_eq!((boost.server, boost.from_priority), (prio(SERVER, 30), 10));
    assert_eq!((boost.client, boost.time_ns), (prio(CLIENT, 30), 9));
}

/// Seen on QEMU with 4 CPUs: the client sends while the server is Ready at
/// 10; the kernel raises the server at once, but the trace shows the raise
/// only when the server next runs, so a medium that ran while the server
/// waited for a CPU is dispatch delay, not missing inheritance.
#[test]
fn server_that_first_runs_at_the_client_priority_is_not_an_inversion() {
    let mut f = IpcFinder::new(0);
    exchange(&mut f, 0, 30);
    at(&mut f, SERVER, 12_000, Ready, 10);
    at(&mut f, CLIENT, 12_001, Running, 30);
    call(&mut f, 12_002, 11, vec![5, 1, 0, 0], CLIENT);
    at(&mut f, CLIENT, 12_003, Send, 30);
    at(&mut f, MEDIUM, 12_003, Running, 20);
    at(&mut f, MEDIUM, 12_011, Ready, 20);
    at(&mut f, SERVER, 12_011, Running, 30);
    let out = f.finish(21_000);
    assert!(out.inversions.is_empty(), "{:?}", out.inversions);
}
