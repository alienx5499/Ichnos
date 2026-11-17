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

//! The report's per-thread sections: the worst sync waits and, on traces
//! without the demo's latency markers, the worst wakeup latencies.

use crate::doc::Block;
use crate::units::ns;
use ichnos_core::{Summary, ThreadKey, WaitRecord, WaitStat};
use std::cmp::Reverse;

/// Threads in the wakeup table; JSON has them all.
const WAKEUP_ROWS: usize = 5;

pub fn waits(s: &Summary) -> Vec<Block> {
    let rows = [("mutex", &s.waits.mutex), ("semaphore", &s.waits.semaphore)]
        .into_iter()
        .map(|(kind, stat)| wait_row(s, kind, stat))
        .collect();
    vec![
        Block::Heading("Worst sync waits".into()),
        Block::Table {
            header: vec!["kind", "waits", "worst", "object", "waiter", "holder", "at"],
            rows,
        },
    ]
}

fn wait_row(s: &Summary, kind: &str, stat: &WaitStat) -> Vec<String> {
    let prio = |p: Option<u32>| p.map_or(String::new(), |p| format!(" prio {p}"));
    let mut row = vec![kind.to_string(), stat.count.to_string()];
    match &stat.worst {
        Some(w) => row.extend([
            ns(w.duration_ns) + open(w),
            w.sync_p.map_or("-".into(), |p| format!("{p:#x}")),
            format!("{}{}", who(s, w.waiter), prio(w.waiter_priority)),
            w.owner.map_or("-".into(), |o| {
                format!("{}{}", who(s, o), prio(w.owner_priority))
            }),
            ns(s.trace.since_start(w.start_ns)),
        ]),
        None => row.extend(std::iter::repeat("-".to_string()).take(5)),
    }
    row
}

/// Marks a wait the trace cut off: it lasted at least as long as shown.
fn open(w: &WaitRecord) -> &'static str {
    match (w.open_at_start, w.open_at_end) {
        (true, true) => " (open at trace start and end)",
        (true, false) => " (open at trace start)",
        (false, true) => " (still open at end)",
        (false, false) => "",
    }
}

/// `tid 20`, or `pid/tid name` when the report covers several processes,
/// where small tids repeat in every process.
fn who(s: &Summary, key: ThreadKey) -> String {
    if s.processes.len() < 2 {
        return format!("tid {}", key.tid);
    }
    let name = s
        .processes
        .iter()
        .find(|p| p.pid == key.pid)
        .and_then(|p| p.name.as_deref())
        .and_then(|n| n.rsplit('/').next());
    match name {
        Some(n) => format!("{}/{} {n}", key.pid, key.tid),
        None => format!("{}/{}", key.pid, key.tid),
    }
}

/// Ready to running per thread, worst first; only on traces without the
/// demo's markers, whose own latency section says nothing there.
pub fn wakeups(s: &Summary) -> Vec<Block> {
    if !s.markers.named().is_empty() {
        return Vec::new();
    }
    let mut threads: Vec<_> = s
        .threads
        .iter()
        .filter_map(|t| t.wakeup.as_ref().map(|w| (t, w)))
        .collect();
    if threads.is_empty() {
        return Vec::new();
    }
    threads.sort_by_key(|(_, w)| Reverse(w.max_ns));
    let rows = threads.iter().take(WAKEUP_ROWS).map(|(t, w)| {
        let key = ThreadKey {
            pid: t.pid,
            tid: t.tid,
        };
        vec![
            who(s, key),
            t.name.clone().unwrap_or_else(|| "-".into()),
            w.count.to_string(),
            ns(w.p50_ns),
            ns(w.p99_ns),
            ns(w.max_ns),
        ]
    });
    vec![
        Block::Heading(format!(
            "Worst wakeup latency: {} of {} threads",
            threads.len().min(WAKEUP_ROWS),
            threads.len()
        )),
        Block::Table {
            header: vec!["thread", "name", "wakeups", "p50", "p99", "max"],
            rows: rows.collect(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc;
    use crate::test_summary::{stats, SummaryBuilder};
    use ichnos_core::ProcessFacts;

    fn two_processes(b: SummaryBuilder) -> Summary {
        let mut s = b.all_processes().build();
        s.processes = [(1, "proc/boot/procnto"), (6, "usr/sbin/io-sock")]
            .map(|(pid, name)| ProcessFacts {
                pid,
                name: Some(name.into()),
            })
            .into();
        s
    }

    #[test]
    fn open_waits_are_marked() {
        let mut s = SummaryBuilder::new()
            .sem_wait(1, 4, 738_000, 2_004_290_000)
            .build();
        let w = s.waits.semaphore.worst.as_mut().unwrap();
        (w.open_at_start, w.open_at_end) = (true, true);
        let text = doc::text(&waits(&s));
        assert!(
            text.contains(
                "semaphore  1      2.004 s (open at trace start and end)  -       tid 4 prio 10"
            ),
            "{text}"
        );
        let w = s.waits.semaphore.worst.as_mut().unwrap();
        w.open_at_start = false;
        assert!(doc::text(&waits(&s)).contains("2.004 s (still open at end)"));
    }

    #[test]
    fn several_processes_name_the_process() {
        let s = two_processes(SummaryBuilder::new().sem_wait(6, 20, 0, 109_000));
        let text = doc::text(&waits(&s));
        assert!(text.contains("6/20 io-sock prio 10"), "{text}");
        let one = SummaryBuilder::new().sem_wait(6, 20, 0, 109_000).build();
        assert!(doc::text(&waits(&one)).contains("  tid 20 prio 10"));
    }

    #[test]
    fn wakeup_table_lists_the_worst_five_without_markers() {
        let mut b = SummaryBuilder::new();
        for tid in 1..=7 {
            b = b.thread(
                6,
                tid,
                &format!("worker {tid}"),
                Some(stats(10, tid as u64 * 1_000)),
            );
        }
        let s = two_processes(b.thread(1, 3, "idle", None));
        let text = doc::text(&wakeups(&s));
        assert!(
            text.contains("Worst wakeup latency: 5 of 7 threads"),
            "{text}"
        );
        let rows: Vec<&str> = text.lines().skip(3).collect();
        assert_eq!(rows.len(), 5, "{text}");
        assert!(
            rows[0].starts_with("  6/7 io-sock  worker 7  10       7.0 us"),
            "{text}"
        );
        assert!(rows[4].starts_with("  6/3 io-sock  worker 3"), "{text}");
        let mut marked = s.clone();
        marked.markers.loops = 1;
        marked.markers.response = Some(stats(1, 1));
        assert!(wakeups(&marked).is_empty());
    }
}
