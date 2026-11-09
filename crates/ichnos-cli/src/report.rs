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

use crate::doc::Block;
use crate::units::ns;
use ichnos_core::{Inversion, Stats, Summary, ThreadPrio, WaitStat};
use std::path::Path;

/// Longer lists are cut so a PR comment stays readable; JSON has them all.
const MAX_ROWS: usize = 20;

pub fn report(path: &Path, s: &Summary) -> Vec<Block> {
    let mut out = vec![Block::Title(format!("ichnos report: {}", path.display()))];
    out.extend(facts(s));
    out.extend(inversions(s));
    out.extend(boosts(s));
    out.extend(markers(s));
    out.extend(waits(s));
    out
}

pub fn inversion_lines(s: &Summary) -> Vec<String> {
    s.inversions
        .iter()
        .map(|i| {
            format!(
                "at {} for {}: mutex {:#x}, owner {}, waiter {}, medium {} on cpu {}",
                ns(i.start_ns.saturating_sub(s.trace.start_ns)),
                ns(i.duration_ns),
                i.sync_p,
                owner(i),
                thread(&i.waiter),
                thread(&i.medium),
                i.cpu
            )
        })
        .collect()
}

fn thread(t: &ThreadPrio) -> String {
    format!("tid {} prio {}", t.tid, t.priority)
}

/// The thread that held things up, and the mutex holder it was reached through.
fn owner(i: &Inversion) -> String {
    match &i.via {
        Some(via) => format!("{} via {}", thread(&i.owner), thread(via)),
        None => thread(&i.owner),
    }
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
        ns(t.end_ns.saturating_sub(t.start_ns))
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
    let totals = &s.inversion_totals;
    let mut out = vec![Block::Heading(format!(
        "Priority inversions: {}{}",
        totals.count,
        if totals.count > 0 {
            format!(
                ", worst {}, total {}",
                ns(totals.worst_ns),
                ns(totals.total_ns)
            )
        } else {
            String::new()
        }
    ))];
    if s.inversions.is_empty() {
        return out;
    }
    let rows = s.inversions.iter().take(MAX_ROWS).map(|i| {
        vec![
            format!("{:#x}", i.sync_p),
            owner(i),
            thread(&i.waiter),
            thread(&i.medium),
            ns(i.start_ns.saturating_sub(s.trace.start_ns)),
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
            format!("{:#x}", b.sync_p),
            format!(
                "tid {} prio {} -> {}",
                b.owner.tid, b.from_priority, b.owner.priority
            ),
            thread(&b.waiter),
            ns(b.time_ns.saturating_sub(s.trace.start_ns)),
        ]
    });
    out.push(Block::Table {
        header: vec!["mutex", "owner", "for waiter", "at"],
        rows: rows.collect(),
    });
    out.extend(more(s.boosts.len()));
    out
}

fn more(len: usize) -> Option<Block> {
    (len > MAX_ROWS)
        .then(|| Block::Line(format!("... {} more (see --format json)", len - MAX_ROWS)))
}

fn markers(s: &Summary) -> Vec<Block> {
    let m = &s.markers;
    let mut out = vec![Block::Heading(format!(
        "Marker latency: {} loops, {} deadline misses",
        m.loops, m.deadline_misses
    ))];
    let named = [
        ("wake latency", &m.wake_latency),
        ("response", &m.response),
        ("lock wait", &m.lock_wait),
    ];
    let rows: Vec<Vec<String>> = named
        .into_iter()
        .filter_map(|(name, stats)| stats.as_ref().map(|st| stat_row(name, st)))
        .collect();
    if rows.is_empty() {
        out.push(Block::Line("no latency markers in this trace".into()));
    } else {
        out.push(Block::Table {
            header: vec!["metric", "count", "p50", "p90", "p99", "max"],
            rows,
        });
    }
    out
}

fn stat_row(name: &str, st: &Stats) -> Vec<String> {
    vec![
        name.into(),
        st.count.to_string(),
        ns(st.p50_ns),
        ns(st.p90_ns),
        ns(st.p99_ns),
        ns(st.max_ns),
    ]
}

fn waits(s: &Summary) -> Vec<Block> {
    let rows = [("mutex", &s.waits.mutex), ("semaphore", &s.waits.semaphore)]
        .into_iter()
        .map(|(kind, stat)| wait_row(kind, stat, s.trace.start_ns))
        .collect();
    vec![
        Block::Heading("Worst sync waits".into()),
        Block::Table {
            header: vec!["kind", "waits", "worst", "object", "waiter", "holder", "at"],
            rows,
        },
    ]
}

fn wait_row(kind: &str, stat: &WaitStat, start_ns: u64) -> Vec<String> {
    let prio = |p: Option<u32>| p.map_or(String::new(), |p| format!(" prio {p}"));
    let mut row = vec![kind.to_string(), stat.count.to_string()];
    match &stat.worst {
        Some(w) => row.extend([
            ns(w.duration_ns),
            w.sync_p.map_or("-".into(), |p| format!("{p:#x}")),
            format!("tid {}{}", w.waiter.tid, prio(w.waiter_priority)),
            w.owner.map_or("-".into(), |o| {
                format!("tid {}{}", o.tid, prio(w.owner_priority))
            }),
            ns(w.start_ns.saturating_sub(start_ns)),
        ]),
        None => row.extend(std::iter::repeat("-".to_string()).take(5)),
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc;

    #[test]
    fn chained_owner_names_the_direct_holder() {
        let prio = |tid, priority| ThreadPrio {
            pid: 1,
            tid,
            priority,
        };
        let mut i = Inversion {
            sync_p: 0x10,
            owner: prio(6, 5),
            via: None,
            waiter: prio(4, 30),
            medium: prio(3, 20),
            start_ns: 0,
            duration_ns: 1,
            cpu: 0,
            medium_ns: 1,
        };
        assert_eq!(owner(&i), "tid 6 prio 5");
        i.via = Some(prio(2, 10));
        assert_eq!(owner(&i), "tid 6 prio 5 via tid 2 prio 10");
    }

    #[test]
    fn hostile_trace_text_keeps_one_line_per_record() {
        let path = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/inversion-bad.kev"
        ));
        let mut s = crate::load::summarize(path, &Default::default()).unwrap();
        let plain = (
            doc::text(&report(path, &s)),
            doc::markdown(&report(path, &s)),
        );
        let evil = "demo\r\n::error title=x::pwned\n| `y` | <b>&amp;";
        s.process.as_mut().unwrap().name = Some(evil.into());
        s.run_start = Some(evil.into());
        let text = doc::text(&report(path, &s));
        let md = doc::markdown(&report(path, &s));
        assert_eq!(text.lines().count(), plain.0.lines().count());
        assert_eq!(md.lines().count(), plain.1.lines().count());
        assert!(!text.lines().any(|l| l.trim_start().starts_with("::")));
        assert!(text.contains(r"run: demo\u{d}\u{a}::error title=x::pwned\u{a}| `y`"));
        assert!(md.contains(
            r"- run: demo\\u{d}\\u{a}::error title=x::pwned\\u{a}\| \`y\` \| \<b\>\&amp;"
        ));
    }
}
