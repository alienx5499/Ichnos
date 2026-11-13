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

//! The `--lock ipc` captures against `traceprinter`: every message send,
//! receive and named receive exit carries the fields traceprinter shows.

mod common;

use common::{fixture, printed, Printed};
use ichnos_kev::{EventKind, MsgCall};
use std::collections::HashMap;

/// Checks each decoded message call; returns (sends, receives, received).
fn check(name: &str) -> (usize, usize, usize) {
    let (_, printed) = printed(&fixture(&format!("inversion-{name}.traceprinter.txt")));
    let by_time: HashMap<(u32, u8, &str, &str), &Printed> = (printed.iter())
        .map(|p| ((p.lsb, p.cpu, p.label.as_str(), p.name.as_str()), p))
        .collect();
    let mut counts = (0, 0, 0);
    for e in common::sorted_events(&fixture(&format!("inversion-{name}.kev"))) {
        let EventKind::KernelCall(call) = &e.kind else {
            continue;
        };
        let key = |label, name| by_time[&(e.time.lsb(), e.cpu, label, name)];
        let (p, want) = match call.msg_call() {
            Some(MsgCall::Send { coid }) => {
                counts.0 += 1;
                let name = format!("{}/{}", call.name().unwrap(), call.number);
                let p = by_time[&(e.time.lsb(), e.cpu, "KER_CALL", name.as_str())];
                (p, vec![format!("coid:0x{coid:08x}")])
            }
            Some(MsgCall::Receive { chid }) => {
                counts.1 += 1;
                (
                    key("KER_CALL", "MSG_RECEIVEV/14"),
                    vec![format!("chid:0x{chid:08x}")],
                )
            }
            Some(MsgCall::Received {
                rcvid,
                pid,
                tid,
                chid,
                coid,
                priority,
            }) => {
                counts.2 += 1;
                let want = vec![
                    format!("rcvid:0x{rcvid:08x}"),
                    format!("info->pid:{pid}"),
                    format!("info->tid:{tid}"),
                    format!("info->chid:{chid}"),
                    format!("info->coid:{coid}"),
                    format!("info->priority:{priority}"),
                ];
                (key("KER_EXIT", "MSG_RECEIVEV/14"), want)
            }
            None => continue,
        };
        for field in want {
            assert!(
                p.fields.contains(&field),
                "{e}: {field} not in {:?}",
                p.fields
            );
        }
    }
    counts
}

#[test]
fn ipc_message_fields_match() {
    for name in ["ipc-bad", "ipc-fixed"] {
        let (sends, receives, received) = check(name);
        // about 300 requests to the demo's server, plus the system's own traffic
        assert!(
            sends > 300 && receives > 300 && received > 10,
            "{name}: {sends} {receives} {received}"
        );
    }
}
