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

use crate::describe::{boost, thread};
use crate::doc::Block;
use crate::report::{more, totals_title, IPC_INVERSIONS, MAX_ROWS};
use crate::units::{hex_or_dash, ns};
use ichnos_core::{InversionTotals, Summary};

pub fn ipc(s: &Summary) -> Vec<Block> {
    let mut out = inversions(s);
    out.extend(boosts(s));
    out
}

fn inversions(s: &Summary) -> Vec<Block> {
    let found = &s.ipc_inversions;
    if found.is_empty() {
        return Vec::new();
    }
    let rows = found.iter().take(MAX_ROWS).map(|x| {
        vec![
            hex_or_dash(x.chid),
            hex_or_dash(x.coid),
            thread(&x.server),
            thread(&x.client),
            thread(&x.medium),
            ns(s.trace.since_start(x.start_ns)),
            ns(x.duration_ns),
        ]
    });
    let t = InversionTotals::of_durations(found.iter().map(|x| x.duration_ns));
    let mut out = vec![
        Block::Heading(totals_title(IPC_INVERSIONS, &t)),
        Block::Table {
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
        },
    ];
    out.extend(more(found.len()));
    out.push(Block::Line(
        "the server kept its own priority while the client waited on it (a channel made with _NTO_CHF_FIXED_PRIORITY); a default channel lets it run at the client's".into(),
    ));
    out
}

fn boosts(s: &Summary) -> Vec<Block> {
    if s.ipc_boosts.is_empty() {
        return Vec::new();
    }
    let rows = s.ipc_boosts.iter().take(MAX_ROWS).map(|b| {
        vec![
            hex_or_dash(b.chid),
            boost(&b.server, b.from_priority),
            thread(&b.client),
            ns(s.trace.since_start(b.time_ns)),
        ]
    });
    let mut out = vec![
        Block::Heading(format!("Message-passing boosts: {}", s.ipc_boosts.len())),
        Block::Table {
            header: vec!["chid", "server", "for client", "at"],
            rows: rows.collect(),
        },
    ];
    out.extend(more(s.ipc_boosts.len()));
    out
}
