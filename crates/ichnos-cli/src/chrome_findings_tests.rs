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
use serde_json::{json, Value};

fn p(tid: u32, priority: u32) -> ThreadPrio {
    ThreadPrio {
        pid: 7,
        tid,
        priority,
    }
}

/// The findings' records as parsed JSON, so names, hex strings and nulls
/// are checked after a round trip; trace time 1 µs is export time 0.
fn records(findings: &Findings) -> Vec<Value> {
    let mut out = Vec::new();
    push(
        findings,
        |ns| ns.saturating_sub(1_000) as f64 / 1000.0,
        &mut out,
    );
    serde_json::from_str(&serde_json::to_string(&out).unwrap()).unwrap()
}

fn slices(records: &[Value], pid: u32) -> Vec<&Value> {
    let on = |r: &&Value| r["pid"] == pid && r["tid"] == pid && r["ph"] == "X";
    records.iter().filter(on).collect()
}

#[test]
fn ipc_inversions_and_sem_stalls_get_sibling_tracks() {
    let ipc = IpcInversion {
        client: p(4, 30),
        server: p(2, 10),
        medium: p(3, 20),
        chid: Some(1),
        coid: Some(0x4000_0003),
        start_ns: 3_000,
        duration_ns: 2_500,
        cpu: 1,
        medium_ns: 2_500,
    };
    let stall = |sync_p, likely_holder| SemStall {
        sync_p,
        waiter: p(4, 30),
        medium: p(3, 20),
        likely_holder,
        start_ns: 5_000,
        duration_ns: 1_000,
        cpu: 0,
    };
    let findings = Findings {
        ipc: vec![ipc],
        sem: vec![stall(Some(0x8_0010), Some(p(2, 10))), stall(None, None)],
        ..Findings::default()
    };
    let back = records(&findings);
    let ipc = slices(&back, IPC_PID);
    assert_eq!(ipc.len(), 1);
    assert_eq!(ipc[0]["name"], "message-passing inversion");
    assert_eq!((&ipc[0]["ts"], &ipc[0]["dur"]), (&json!(2.0), &json!(2.5)));
    assert_eq!(
        ipc[0]["args"],
        json!({
            "chid": 1, "coid": "0x40000003", "cpu": 1, "duration_us": 2.5,
            "client": { "pid": 7, "tid": 4, "priority": 30 },
            "server": { "pid": 7, "tid": 2, "priority": 10 },
            "medium": { "pid": 7, "tid": 3, "priority": 20 },
        })
    );
    let sem = slices(&back, SEM_PID);
    assert_eq!(sem.len(), 2);
    assert_eq!(sem[0]["name"], "semaphore stall");
    assert_eq!((&sem[0]["ts"], &sem[0]["dur"]), (&json!(4.0), &json!(1.0)));
    assert_eq!(sem[0]["args"]["semaphore"], "0x80010");
    assert_eq!(sem[0]["args"]["likely_holder"], json!(p(2, 10)));
    assert_eq!(
        sem[1]["args"],
        json!({
            "cpu": 0, "duration_us": 1.0, "likely_holder": null, "semaphore": null,
            "waiter": { "pid": 7, "tid": 4, "priority": 30 },
            "medium": { "pid": 7, "tid": 3, "priority": 20 },
        })
    );
    let tracks = back.iter().filter(|r| r["name"] == "process_name");
    let tracks: Vec<_> = tracks.map(|r| &r["args"]["name"]).collect();
    let names = [
        "ichnos: inversions",
        "ichnos: message passing",
        "ichnos: semaphores",
    ];
    assert_eq!(tracks, names);
}

#[test]
fn unknown_channel_and_connection_are_null() {
    let ipc = IpcInversion {
        client: p(4, 30),
        server: p(2, 10),
        medium: p(3, 20),
        chid: None,
        coid: None,
        start_ns: 1_000,
        duration_ns: 0,
        cpu: 0,
        medium_ns: 0,
    };
    let back = records(&Findings {
        ipc: vec![ipc],
        ..Findings::default()
    });
    let ipc = slices(&back, IPC_PID);
    assert_eq!((&ipc[0]["ts"], &ipc[0]["dur"]), (&json!(0.0), &json!(0.0)));
    assert_eq!(
        (&ipc[0]["args"]["chid"], &ipc[0]["args"]["coid"]),
        (&Value::Null, &Value::Null)
    );
}

#[test]
fn mutex_slice_names_the_chain_end() {
    let inv = |chain_end| Inversion {
        sync_p: 0x1ec0,
        owner: p(2, 10),
        chain_end,
        waiter: p(4, 30),
        medium: p(3, 20),
        start_ns: 2_000,
        duration_ns: 1_500,
        cpu: 1,
        medium_ns: 1_500,
    };
    let back = records(&Findings {
        inversions: vec![inv(Some(p(1, 5))), inv(None)],
        ..Findings::default()
    });
    let mutex = slices(&back, INVERSIONS_PID);
    assert_eq!(mutex[0]["name"], "priority inversion");
    assert_eq!(
        mutex[0]["args"],
        json!({
            "chain_end": { "pid": 7, "tid": 1, "priority": 5 },
            "cpu": 1, "duration_us": 1.5, "mutex": "0x1ec0",
            "medium": { "pid": 7, "tid": 3, "priority": 20 },
            "owner": { "pid": 7, "tid": 2, "priority": 10 },
            "waiter": { "pid": 7, "tid": 4, "priority": 30 },
        })
    );
    assert_eq!(mutex[1]["args"]["chain_end"], Value::Null);
}

#[test]
fn empty_kinds_add_no_track() {
    let back = records(&Findings::default());
    assert_eq!(back.len(), 1, "only the inversions track's name");
    assert_eq!(back[0]["args"]["name"], "ichnos: inversions");
}
