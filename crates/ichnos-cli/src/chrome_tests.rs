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
use ichnos_core::{Inversion, ThreadPrio};
use ichnos_kev::{Class, ProcessEvent, Sched, ThreadEvent, ThreadState, Timestamp};
use serde_json::{json, Value};

fn at(us: u64, cpu: u8, code: u16, kind: EventKind) -> Event {
    let time = Timestamp {
        cycles: us * 1000,
        ns: us * 1000,
    };
    Event {
        cpu,
        time,
        class: Class::ProcessThread,
        code,
        injected: false,
        kind,
        offset: 0,
    }
}

fn thread(us: u64, cpu: u8, tid: u32, state: ThreadState, priority: u32) -> Event {
    let sched = Some(Sched {
        priority,
        policy: 1,
    });
    let kind = EventKind::Thread(ThreadEvent {
        state,
        pid: 7,
        tid,
        sched,
    });
    at(us, cpu, 0, kind)
}

fn run(events: &[Event], inversions: &[Inversion]) -> Vec<Record> {
    let mut mapper = ChromeMapper::default();
    let mut out = Vec::new();
    for event in events {
        mapper.push(event, &mut out);
    }
    let findings = Findings {
        inversions: inversions.to_vec(),
        ..Findings::default()
    };
    out.extend(mapper.finish(&findings));
    out
}

fn args(r: &Record) -> Value {
    serde_json::to_value(&r.args).unwrap()
}

fn slices(records: &[Record]) -> Vec<(&str, u32, f64, f64)> {
    let x = records.iter().filter(|r| r.ph == "X");
    x.map(|r| (&*r.name, r.tid, r.ts, r.dur.unwrap())).collect()
}

#[test]
fn running_slice_opens_and_closes_on_the_next_state() {
    let out = run(
        &[
            thread(100, 0, 2, ThreadState::Running, 10),
            thread(150, 0, 2, ThreadState::Mutex, 10),
            thread(400, 1, 3, ThreadState::Ready, 20),
        ],
        &[],
    );
    let x = slices(&out);
    assert_eq!(x[0], ("RUNNING", 2, 0.0, 50.0));
    // the mutex wait is still open at the last event, so it ends there
    assert!(x.contains(&("MUTEX", 2, 50.0, 250.0)));
    assert!(x.contains(&("READY", 3, 300.0, 0.0)));
    assert_eq!(args(&out[0]), json!({ "cpu": 0, "priority": 10 }));
}

#[test]
fn priority_and_cpu_changes_split_a_running_slice() {
    let out = run(
        &[
            thread(0, 0, 2, ThreadState::Running, 10),
            thread(10, 0, 2, ThreadState::Running, 30),
            thread(30, 1, 2, ThreadState::Running, 30),
            thread(40, 1, 2, ThreadState::Dead, 30),
        ],
        &[],
    );
    let x: Vec<_> = out.iter().filter(|r| r.ph == "X").collect();
    assert_eq!(x.len(), 3, "a dead thread opens no slice");
    assert_eq!(args(x[1]), json!({ "cpu": 0, "priority": 30 }));
    assert_eq!(args(x[2]), json!({ "cpu": 1, "priority": 30 }));
}

#[test]
fn names_each_thread_and_process_once() {
    let name = |tid| ProcessEvent::ThreadName {
        pid: 7,
        tid,
        name: "worker".into(),
    };
    let proc = ProcessEvent::CreateName {
        ppid: 1,
        pid: 7,
        name: "ichnos-demo".into(),
    };
    let out = run(
        &[
            at(0, 0, 0, EventKind::Process(proc)),
            thread(0, 0, 2, ThreadState::Running, 10),
            thread(5, 0, 2, ThreadState::Ready, 10),
            at(6, 0, 0, EventKind::Process(name(2))),
            thread(7, 0, 3, ThreadState::Running, 20),
        ],
        &[],
    );
    let meta: Vec<_> = out.iter().filter(|r| r.ph == "M").collect();
    let names: Vec<_> = meta.iter().map(|r| args(r)["name"].clone()).collect();
    assert_eq!(
        names,
        [
            "ichnos: inversions",
            "worker (tid 2) prio 10",
            "tid 3 prio 20",
            "ichnos-demo"
        ]
    );
}

#[test]
fn markers_go_to_the_running_thread_or_the_global_track() {
    let marker = |us, code| at(us, 0, code, EventKind::User(UserData::Pair(5, 900)));
    let out = run(
        &[
            marker(0, 10),
            thread(1, 0, 4, ThreadState::Running, 30),
            marker(2, 12),
        ],
        &[],
    );
    let i: Vec<_> = out.iter().filter(|r| r.ph == "i").collect();
    assert_eq!((&*i[0].name, i[0].s), ("loop start", Some("g")));
    assert_eq!(
        (&*i[1].name, i[1].tid, i[1].s),
        ("deadline miss", 4, Some("t"))
    );
    assert_eq!(args(i[1]), json!({ "d0": 5, "d1": 900 }));
}

#[test]
fn inversions_get_their_own_track() {
    let prio = |tid, priority| ThreadPrio {
        pid: 7,
        tid,
        priority,
    };
    let inv = Inversion {
        sync_p: 0x1e_cbaf_8af0,
        owner: prio(2, 10),
        chain_end: None,
        waiter: prio(4, 30),
        medium: prio(3, 20),
        start_ns: 3_000,
        duration_ns: 1_500,
        cpu: 0,
        medium_ns: 1_500,
    };
    let out = run(&[thread(1, 0, 2, ThreadState::Running, 10)], &[inv]);
    let x = out.iter().find(|r| r.pid == INVERSIONS_PID && r.ph == "X");
    let x = x.unwrap();
    assert_eq!(
        (&*x.name, x.ts, x.dur),
        ("priority inversion", 2.0, Some(1.5))
    );
    assert_eq!(args(x)["mutex"], "0x1ecbaf8af0");
    assert_eq!(
        (args(x)["cpu"].clone(), args(x).get("medium_cpu")),
        (json!(0), None)
    );
    assert_eq!(
        args(x)["waiter"],
        json!({ "pid": 7, "tid": 4, "priority": 30 })
    );
}

#[test]
fn hostile_names_stay_escaped_json() {
    let hostile = "\"},{\"ph\":\"X\"}\n\u{0}</script>";
    let kind = EventKind::Process(ProcessEvent::ThreadName {
        pid: 7,
        tid: 2,
        name: hostile.into(),
    });
    // names attach to threads the trace has shown, as in the analysis
    let created = EventKind::Thread(ThreadEvent {
        state: ThreadState::Create,
        pid: 7,
        tid: 2,
        sched: None,
    });
    let text = EventKind::User(UserData::Text(hostile.into()));
    let out = run(
        &[at(0, 0, 0, created), at(0, 0, 0, kind), at(1, 0, 1, text)],
        &[],
    );
    let json = serde_json::to_string(&out).unwrap();
    let back: Vec<Value> = serde_json::from_str(&json).unwrap();
    assert_eq!(back.len(), out.len());
    assert!(!json.contains('\n'));
    assert!(back.iter().any(|r| r["args"]["text"] == hostile));
    let thread = back.iter().find(|r| r["name"] == "thread_name").unwrap();
    assert_eq!(thread["args"]["name"], format!("{hostile} (tid 2)"));
}

#[path = "chrome_lanes_tests.rs"]
mod lanes;
