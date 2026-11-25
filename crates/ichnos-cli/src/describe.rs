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

//! Threads and inversions in words, shared by the report, the gate, the
//! viewer and the MCP tools. Two registers: terse for tables, gate lines and
//! the `ichnos inversions` listing (`tid 4 prio 30`), prose for the MCP
//! sentences (`tid 4 (prio 30)`). An inversion has three wordings on
//! purpose: the gate's (no duration), the listing's (`inversion_lines`, with
//! time and cpu) and the MCP sentence; all name the owner via `owner_chain`
//! or `owner_prose`.

use crate::units::ns;
use ichnos_core::{Inversion, Marker, MarkerStats, Stats, ThreadPrio};

/// `tid 4 prio 30`, for tables and gate lines.
pub fn thread(t: &ThreadPrio) -> String {
    format!("tid {} prio {}", t.tid, t.priority)
}

/// ` prio 30` after a thread name, or nothing when the priority is unknown.
pub fn prio_suffix(priority: Option<u32>) -> String {
    priority.map_or(String::new(), |p| format!(" prio {p}"))
}

/// `tid 4 (prio 30)`, for sentences.
pub fn thread_prose(t: &ThreadPrio) -> String {
    format!("tid {} (prio {})", t.tid, t.priority)
}

/// `tid 2 prio 10 -> 30`: a thread raised from `from` to its priority now.
pub fn boost(t: &ThreadPrio, from: u32) -> String {
    format!("tid {} prio {from} -> {}", t.tid, t.priority)
}

/// Why a semaphore stall is not fixed by priority inheritance; the report
/// and the gate both say it.
pub const SEM_NO_OWNER: &str = "a semaphore has no owner, so no priority inheritance applies; a mutex with PTHREAD_PRIO_INHERIT would bound the wait";

/// `, itself waiting on tid 6 prio 5` when the mutex owner was blocked on a
/// chain of mutexes, else nothing.
pub fn chain_suffix(i: &Inversion) -> String {
    i.chain_end.map_or(String::new(), |end| {
        format!(", itself waiting on {}", thread(&end))
    })
}

/// The mutex owner, and the end of the chain when it was itself waiting.
pub fn owner_chain(i: &Inversion) -> String {
    format!("{}{}", thread(&i.owner), chain_suffix(i))
}

/// [`owner_chain`] for sentences.
pub fn owner_prose(i: &Inversion) -> String {
    match &i.chain_end {
        Some(end) => format!(
            "{}, which was itself waiting on {}",
            thread_prose(&i.owner),
            thread_prose(end)
        ),
        None => thread_prose(&i.owner),
    }
}

/// The gate's form: [`owner_chain`], no duration or cpu.
pub fn inversion_sentence(i: &Inversion) -> String {
    let comma = if i.chain_end.is_some() { "," } else { "" };
    format!(
        "waiter {} blocked on mutex {:#x} held by {}{comma} while {} ran",
        thread(&i.waiter),
        i.sync_p,
        owner_chain(i),
        thread(&i.medium)
    )
}

/// The MCP form: the whole chain, the duration and the cpu.
pub fn inversion_prose(i: &Inversion) -> String {
    format!(
        "{} waited {} for mutex {:#x} held by {} while {} ran on cpu {}",
        thread_prose(&i.waiter),
        ns(i.duration_ns),
        i.sync_p,
        owner_prose(i),
        thread_prose(&i.medium),
        i.cpu
    )
}

/// A marker's name, from the workload's marker table (qnx/README.md).
pub fn marker_name(m: Marker) -> &'static str {
    match m {
        Marker::RunStart => "run start",
        Marker::RunSummary => "run summary",
        Marker::LoopStart => "loop start",
        Marker::LoopEnd => "loop end",
        Marker::DeadlineMiss => "deadline miss",
        Marker::LockRequest => "lock request",
        Marker::LockAcquired => "lock acquired",
        Marker::LockReleased => "lock released",
    }
}

/// The marker statistics a trace has, with their display names, in display order.
pub fn marker_stats(m: &MarkerStats) -> Vec<(&'static str, &Stats)> {
    [
        ("wake latency", &m.wake_latency),
        ("response", &m.response),
        ("lock wait", &m.lock_wait),
    ]
    .into_iter()
    .filter_map(|(name, stats)| stats.as_ref().map(|s| (name, s)))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inversion(chain_end: Option<ThreadPrio>) -> Inversion {
        let t = |tid, priority| ThreadPrio {
            pid: 1,
            tid,
            priority,
        };
        Inversion {
            sync_p: 0x10,
            owner: t(2, 10),
            chain_end,
            waiter: t(4, 30),
            medium: t(3, 20),
            start_ns: 0,
            duration_ns: 2_000_000,
            cpu: 1,
            medium_ns: 1,
        }
    }

    #[test]
    fn both_sentences_name_the_same_threads() {
        let i = inversion(None);
        assert_eq!(
            inversion_sentence(&i),
            "waiter tid 4 prio 30 blocked on mutex 0x10 held by tid 2 prio 10 while tid 3 prio 20 ran"
        );
        assert_eq!(
            inversion_prose(&i),
            "tid 4 (prio 30) waited 2.00 ms for mutex 0x10 held by tid 2 (prio 10) while tid 3 (prio 20) ran on cpu 1"
        );
    }

    #[test]
    fn gate_sentence_names_the_mutex_owner_in_a_chain() {
        let end = ThreadPrio {
            pid: 1,
            tid: 6,
            priority: 5,
        };
        assert_eq!(
            inversion_sentence(&inversion(Some(end))),
            "waiter tid 4 prio 30 blocked on mutex 0x10 held by tid 2 prio 10, itself waiting on tid 6 prio 5, while tid 3 prio 20 ran"
        );
    }

    #[test]
    fn marker_names_and_stats_in_display_order() {
        assert_eq!(
            Marker::from_code(22).map(marker_name),
            Some("lock released")
        );
        let stats = Stats {
            count: 1,
            min_ns: 1,
            p50_ns: 1,
            p90_ns: 1,
            p99_ns: 1,
            max_ns: 1,
        };
        let m = MarkerStats {
            lock_wait: Some(stats),
            wake_latency: Some(stats),
            ..MarkerStats::default()
        };
        let names: Vec<&str> = marker_stats(&m).into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["wake latency", "lock wait"]);
    }
}
