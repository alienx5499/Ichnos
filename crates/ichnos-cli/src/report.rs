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

//! Turns a `Summary` into report blocks. Times are shown from trace start.

use crate::describe::{boost, owner_chain as owner, thread, SEM_NO_OWNER};
use crate::doc::Block;
use crate::units::{hex, hex_or_dash, ns};
use ichnos_core::{InversionTotals, MarkerStats, Stats, Summary};
use std::path::Path;

/// Longer lists are cut so a PR comment stays readable; JSON has them all.
pub(crate) const MAX_ROWS: usize = 20;

pub fn report(path: &Path, s: &Summary) -> Vec<Block> {
    let mut out = vec![Block::Title(format!("ichnos report: {}", path.display()))];
    out.extend(facts(s));
    out.extend(inversions(s));
    out.extend(boosts(s));
    out.extend(sem_stalls(s));
    out.extend(crate::report_ipc::ipc(s));
    out.extend(markers(s));
    out.extend(crate::report_waits::wakeups(s));
    out.extend(crate::report_waits::waits(s));
    out
}

fn facts(s: &Summary) -> Vec<Block> {
    let t = &s.trace;
    let system: Vec<&str> = [&t.sysname, &t.release, &t.machine]
        .into_iter()
        .filter_map(|v| v.as_deref())
        .collect();
    let mut out = vec![Block::Line(format!(
        "trace: {}, {} CPU(s), {} events over {}",
        if system.is_empty() {
            "unknown system".into()
        } else {
            system.join(" ")
        },
        t.cpu_num,
        t.events,
        ns(t.since_start(t.end_ns))
    ))];
    out.push(Block::Line(match &s.process {
        Some(p) => format!(
            "process: pid {} ({})",
            p.pid,
            p.name.as_deref().unwrap_or("unnamed")
        ),
        None => "process: all".into(),
    }));
    if let Some(run) = &s.run_start {
        out.push(Block::Line(format!("run: {run}")));
    }
    out
}

fn inversions(s: &Summary) -> Vec<Block> {
    let mut out = vec![Block::Heading(totals_title(
        "Priority inversions",
        &s.inversion_totals,
    ))];
    if s.inversions.is_empty() {
        return out;
    }
    let rows = s.inversions.iter().take(MAX_ROWS).map(|i| {
        vec![
            hex(i.sync_p),
            owner(i),
            thread(&i.waiter),
            thread(&i.medium),
            ns(s.trace.since_start(i.start_ns)),
            ns(i.duration_ns),
        ]
    });
    out.push(Block::Table {
        header: vec![
            "mutex",
            "owner",
            "waiter",
            "medium (ran)",
            "start",
            "duration",
        ],
        rows: rows.collect(),
    });
    out.extend(more(s.inversions.len()));
    out
}

/// Count, worst and total of some durations, as a section heading shows them.
pub(crate) fn totals(durations: impl IntoIterator<Item = u64>) -> InversionTotals {
    let zero = InversionTotals {
        count: 0,
        total_ns: 0,
        worst_ns: 0,
    };
    durations.into_iter().fold(zero, |t, d| InversionTotals {
        count: t.count + 1,
        total_ns: t.total_ns + d,
        worst_ns: t.worst_ns.max(d),
    })
}

/// `Label: 3, worst 2.00 ms, total 5.00 ms`, or `Label: 0`.
pub(crate) fn totals_title(label: &str, t: &InversionTotals) -> String {
    let mut title = format!("{label}: {}", t.count);
    if t.count > 0 {
        title += &format!(", worst {}, total {}", ns(t.worst_ns), ns(t.total_ns));
    }
    title
}

fn boosts(s: &Summary) -> Vec<Block> {
    let mut out = vec![Block::Heading(format!(
        "Priority inheritance boosts: {}",
        s.boosts.len()
    ))];
    if s.boosts.is_empty() {
        return out;
    }
    let rows = s.boosts.iter().take(MAX_ROWS).map(|b| {
        vec![
            hex(b.sync_p),
            boost(&b.owner, b.from_priority),
            thread(&b.waiter),
            ns(s.trace.since_start(b.time_ns)),
        ]
    });
    out.push(Block::Table {
        header: vec!["mutex", "owner", "for waiter", "at"],
        rows: rows.collect(),
    });
    out.extend(more(s.boosts.len()));
    out
}

/// Shown only when there are stalls, so reports of mutex runs stay as they were.
fn sem_stalls(s: &Summary) -> Vec<Block> {
    if s.sem_stalls.is_empty() {
        return Vec::new();
    }
    let rows = s.sem_stalls.iter().take(MAX_ROWS).map(|x| {
        vec![
            hex_or_dash(x.sync_p),
            thread(&x.waiter),
            thread(&x.ran),
            x.likely_holder.as_ref().map_or("-".into(), thread),
            ns(s.trace.since_start(x.start_ns)),
            ns(x.duration_ns),
        ]
    });
    let t = totals(s.sem_stalls.iter().map(|x| x.duration_ns));
    let mut out = vec![
        Block::Heading(totals_title("Semaphore stalls", &t)),
        Block::Table {
            header: vec![
                "semaphore",
                "waiter",
                "ran",
                "likely holder",
                "start",
                "duration",
            ],
            rows: rows.collect(),
        },
    ];
    out.extend(more(s.sem_stalls.len()));
    out.push(Block::Line(SEM_NO_OWNER.into()));
    out
}

pub(crate) fn more(len: usize) -> Option<Block> {
    (len > MAX_ROWS)
        .then(|| Block::Line(format!("... {} more (see --format json)", len - MAX_ROWS)))
}

/// The marker latency heading; the viewer's Latency tab shows it too.
pub(crate) fn markers_title(m: &MarkerStats) -> String {
    format!(
        "Marker latency: {} loops, {} deadline misses",
        m.loops, m.deadline_misses
    )
}

pub(crate) const NO_MARKERS: &str = "no latency markers in this trace";
pub(crate) const STAT_HEADER: [&str; 6] = ["metric", "count", "p50", "p90", "p99", "max"];

fn markers(s: &Summary) -> Vec<Block> {
    let m = &s.markers;
    let mut out = vec![Block::Heading(markers_title(m))];
    let rows: Vec<Vec<String>> = m
        .named()
        .into_iter()
        .map(|(name, st)| stat_row(name, st))
        .collect();
    if rows.is_empty() {
        out.push(Block::Line(NO_MARKERS.into()));
    } else {
        out.push(Block::Table {
            header: STAT_HEADER.to_vec(),
            rows,
        });
    }
    out
}

pub(crate) fn stat_row(name: &str, st: &Stats) -> Vec<String> {
    vec![
        name.into(),
        st.count.to_string(),
        ns(st.p50_ns),
        ns(st.p90_ns),
        ns(st.p99_ns),
        ns(st.max_ns),
    ]
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
