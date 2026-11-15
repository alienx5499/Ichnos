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

//! The report section for message-passing inversions and server boosts.
//! Shown only when there are some, so other reports stay as they were.

use crate::describe::thread;
use crate::doc::Block;
use crate::report::{more, MAX_ROWS};
use crate::units::ns;
use ichnos_core::Summary;

pub fn ipc(s: &Summary) -> Vec<Block> {
    let mut out = Vec::new();
    let found = &s.ipc_inversions;
    if let Some(worst) = found.iter().map(|x| x.duration_ns).max() {
        let total: u64 = found.iter().map(|x| x.duration_ns).sum();
        let id = |v: Option<u32>| v.map_or("-".into(), |v| format!("{v:#x}"));
        let rows = found.iter().take(MAX_ROWS).map(|x| {
            vec![
                id(x.chid),
                id(x.coid),
                thread(&x.server),
                thread(&x.client),
                thread(&x.medium),
                ns(x.start_ns.saturating_sub(s.trace.start_ns)),
                ns(x.duration_ns),
            ]
        });
        out.push(Block::Heading(format!(
            "Message-passing inversions: {}, worst {}, total {}",
            found.len(),
            ns(worst),
            ns(total)
        )));
        out.push(Block::Table {
            header: vec![
                "chid",
                "coid",
                "server",
                "client",
                "medium (ran)",
                "start",
                "duration",
            ],
            rows: rows.collect(),
        });
        out.extend(more(found.len()));
        out.push(Block::Line(
            "the server kept its own priority while the client waited on it (a channel made with _NTO_CHF_FIXED_PRIORITY); a default channel lets it run at the client's".into(),
        ));
    }
    if !s.ipc_boosts.is_empty() {
        let rows = s.ipc_boosts.iter().take(MAX_ROWS).map(|b| {
            vec![
                b.chid.map_or("-".into(), |v| format!("{v:#x}")),
                format!(
                    "tid {} prio {} -> {}",
                    b.server.tid, b.from_priority, b.server.priority
                ),
                thread(&b.client),
                ns(b.time_ns.saturating_sub(s.trace.start_ns)),
            ]
        });
        out.push(Block::Heading(format!(
            "Message-passing boosts: {}",
            s.ipc_boosts.len()
        )));
        out.push(Block::Table {
            header: vec!["chid", "server", "for client", "at"],
            rows: rows.collect(),
        });
        out.extend(more(s.ipc_boosts.len()));
    }
    out
}
