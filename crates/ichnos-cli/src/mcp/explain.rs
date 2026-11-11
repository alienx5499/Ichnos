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

//! One inversion as facts and fixed guidance. Every sentence here is built
//! from the summary, so an assistant quoting it repeats what the trace shows.

use crate::units::ns;
use ichnos_core::{Inversion, Summary, ThreadPrio};
use serde_json::{json, Value};

fn thread(t: &ThreadPrio) -> String {
    format!("tid {} (prio {})", t.tid, t.priority)
}

fn who(t: &ThreadPrio) -> Value {
    json!({"pid": t.pid, "tid": t.tid, "prio": t.priority})
}

/// The direct mutex holder, and the end of the chain when it was itself waiting.
fn holder(i: &Inversion) -> String {
    match &i.via {
        Some(via) => format!(
            "{}, which was itself waiting on {}",
            thread(via),
            thread(&i.owner)
        ),
        None => thread(&i.owner),
    }
}

pub fn sentence(i: &Inversion) -> String {
    format!(
        "{} waited {} for mutex {:#x} held by {} while {} ran on cpu {}",
        thread(&i.waiter),
        ns(i.duration_ns),
        i.sync_p,
        holder(i),
        thread(&i.medium),
        i.cpu
    )
}

/// Inversion `index` of `s` (which must exist) as plain fields.
pub fn facts(s: &Summary, index: usize) -> Value {
    let i = &s.inversions[index];
    let start_ns = i.start_ns.saturating_sub(s.trace.start_ns);
    json!({
        "index": index,
        "start_ms": start_ns as f64 / 1e6,
        "duration_ms": i.duration_ns as f64 / 1e6,
        "start_ns": start_ns,
        "duration_ns": i.duration_ns,
        "mutex": format!("{:#x}", i.sync_p),
        "waiter": who(&i.waiter),
        "owner": who(&i.owner),
        "via": i.via.as_ref().map(who),
        "medium": who(&i.medium),
        "medium_run_ns": i.medium_ns,
        "cpu": i.cpu,
        "sentence": sentence(i),
    })
}

/// Facts, whether priority inheritance acted, remedies, and the limits of a trace.
pub fn explain(s: &Summary, index: usize) -> Value {
    let i = &s.inversions[index];
    let end = i.start_ns + i.duration_ns;
    let holders: Vec<u32> = std::iter::once(i.owner.tid)
        .chain(i.via.map(|v| v.tid))
        .collect();
    let during = s
        .boosts
        .iter()
        .filter(|b| b.sync_p == i.sync_p && holders.contains(&b.owner.tid))
        .filter(|b| (i.start_ns..=end).contains(&b.time_ns))
        .count();
    let finding = if during > 0 {
        format!(
            "The trace records {during} priority inheritance boost(s) of the holder on mutex {:#x} during this inversion, so PTHREAD_PRIO_INHERIT was in effect at least part of the time, yet {} still ran ahead of the waiter for {}.",
            i.sync_p, thread(&i.medium), ns(i.duration_ns)
        )
    } else {
        format!(
            "The trace records no priority inheritance boost of the holder on mutex {:#x} during this inversion ({} boost(s) in the whole analysed scope). A mutex using PTHREAD_PRIO_INHERIT would have raised {} to prio {} while the waiter was blocked.",
            i.sync_p, s.boosts.len(), thread(&i.owner), i.waiter.priority
        )
    };
    let mut remedies = vec![
        format!("Priority inheritance: create the mutex with pthread_mutexattr_setprotocol(&attr, PTHREAD_PRIO_INHERIT) so the holder runs at the waiter's prio {} while it is blocked.", i.waiter.priority),
        format!("Priority ceiling: pthread_mutexattr_setprotocol(&attr, PTHREAD_PRIO_PROTECT) with pthread_mutexattr_setprioceiling at prio {} or above, so any holder runs at least that high.", i.waiter.priority),
        format!("Shorten the critical section: the waiter's {} wait is bounded by how long the holder keeps mutex {:#x}.", ns(i.duration_ns), i.sync_p),
        format!("Avoid sharing the mutex across priority bands: prio {} and prio {} threads use mutex {:#x} while a prio {} thread runs between them.", i.waiter.priority, i.via.unwrap_or(i.owner).priority, i.sync_p, i.medium.priority),
    ];
    if i.via.is_some() {
        remedies.push("The holder was itself blocked on another mutex, so a fix on this mutex alone may not help: every mutex in the chain needs the same protocol.".into());
    }
    let unknown = [
        "Which source lines took and held the mutex: the trace has addresses and thread ids, not code locations.",
        "Which protocol the mutex was created with: the trace records boosts, not mutex attributes.",
        "Why the threads have these priorities and whether the sharing is intended: that is design intent, not trace data.",
    ];
    json!({
        "facts": facts(s, index),
        "boost": {"boosted": during > 0, "boosts_during": during, "boosts_in_scope": s.boosts.len(), "finding": finding},
        "remedies": remedies,
        "unknown": unknown,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn bad() -> Summary {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/inversion-bad.kev"
        );
        crate::load::summarize(Path::new(path), &Default::default()).unwrap()
    }

    #[test]
    fn sentence_names_every_thread() {
        let s = bad();
        assert_eq!(
            sentence(&s.inversions[0]),
            "tid 4 (prio 30) waited 20.42 ms for mutex 0x1ecbaf8af0 held by tid 2 (prio 10) while tid 3 (prio 20) ran on cpu 0"
        );
        let mut i = s.inversions[0].clone();
        i.via = Some(ThreadPrio {
            pid: 1,
            tid: 6,
            priority: 10,
        });
        assert!(sentence(&i)
            .contains("held by tid 6 (prio 10), which was itself waiting on tid 2 (prio 10)"));
    }

    #[test]
    fn explains_a_missing_boost() {
        let e = explain(&bad(), 1);
        assert_eq!(e["facts"]["index"], 1);
        assert_eq!(e["boost"]["boosted"], false);
        assert!(e["boost"]["finding"]
            .as_str()
            .unwrap()
            .contains("no priority inheritance boost"));
        assert_eq!(e["remedies"].as_array().unwrap().len(), 4);
        assert!(e["remedies"][0]
            .as_str()
            .unwrap()
            .contains("PTHREAD_PRIO_INHERIT"));
    }

    #[test]
    fn counts_a_boost_inside_the_episode() {
        let mut s = bad();
        let i = s.inversions[0].clone();
        s.boosts.push(ichnos_core::Boost {
            sync_p: i.sync_p,
            owner: i.owner,
            from_priority: i.owner.priority,
            waiter: i.waiter,
            time_ns: i.start_ns + 1,
        });
        let e = explain(&s, 0);
        assert_eq!(
            (
                e["boost"]["boosted"].clone(),
                e["boost"]["boosts_during"].clone()
            ),
            (json!(true), json!(1))
        );
        assert_eq!(explain(&s, 1)["boost"]["boosted"], false);
    }
}
