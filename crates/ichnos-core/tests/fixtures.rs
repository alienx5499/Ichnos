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

//! The committed QEMU captures of the workload (qnx/README.md): bad mode must
//! show the inversion, fixed mode must show inheritance instead. Expected
//! numbers come from the workload's own summary marker in each trace.

use ichnos_core::{
    analyze, gate, inversion_checks, metric_checks, Baseline, Config, GateOptions, Summary,
    ThreadPrio,
};
use ichnos_kev::SortedReader;

fn summary(mode: &str) -> Summary {
    let path = format!(
        "{}/../../fixtures/inversion-{mode}.kev",
        env!("CARGO_MANIFEST_DIR")
    );
    let reader = SortedReader::from_path(path).unwrap();
    let header = reader.header().clone();
    let events = reader.map(|e| e.unwrap());
    analyze(&header, events, &Config::default()).unwrap()
}

/// A `key=value` number from the workload's summary line (marker code 2).
fn reported(s: &Summary, key: &str) -> u64 {
    let line = s.run_summary.as_deref().expect("no summary marker");
    let prefix = format!("{key}=");
    let value = line.split(' ').find_map(|w| w.strip_prefix(&prefix));
    value
        .unwrap_or_else(|| panic!("{key} not in {line}"))
        .parse()
        .unwrap()
}

fn assert_close(what: &str, ours_ns: u64, want_ns: u64, tolerance_ns: u64) {
    assert!(
        ours_ns.abs_diff(want_ns) <= tolerance_ns,
        "{what}: ours {ours_ns} ns, want {want_ns} ns ± {tolerance_ns}"
    );
}

fn assert_markers_match_workload(s: &Summary, misses: u64) {
    assert_eq!(s.markers.loops, reported(s, "loops"));
    assert_eq!(s.markers.loops, 300);
    assert_eq!(s.markers.deadline_misses, reported(s, "misses"));
    assert_eq!(s.markers.deadline_misses, misses);
    // hdrhistogram keeps 3 significant digits: 0.1 %
    let max = |stats: &Option<ichnos_core::Stats>| stats.as_ref().unwrap().max_ns;
    let want = reported(s, "max_response_us") * 1000;
    assert_close("max response", max(&s.markers.response), want, want / 1000);
    let want = reported(s, "max_wake_us") * 1000;
    assert_close("max wake", max(&s.markers.wake_latency), want, want / 1000);
    // the trace clock and the workload's clock differ by marker overhead only
    let want = reported(s, "max_lock_wait_us") * 1000;
    assert_close("max lock wait", max(&s.markers.lock_wait), want, 50_000);
}

#[test]
fn bad_run_names_the_inversion() {
    let s = summary("bad");
    assert!(s.run_start.as_deref().unwrap().contains("mode=bad"));
    assert!(s.process.is_some());
    assert_eq!(s.inversions.len(), 16);
    assert_eq!(s.unresolved_mutex_waits, 0);
    let pid = s.process.as_ref().unwrap().pid;
    let t = |tid, priority| ThreadPrio { pid, tid, priority };
    for inv in &s.inversions {
        assert_eq!(
            (inv.owner, inv.waiter, inv.medium),
            (t(2, 10), t(4, 30), t(3, 20))
        );
        assert_eq!(inv.cpu, 0);
    }
    let sync_p = s.inversions[0].sync_p;
    assert!(s.inversions.iter().all(|i| i.sync_p == sync_p));
    // the worst episode is the workload's worst lock wait, less the owner's
    // own share of the critical section
    let lock_wait = reported(&s, "max_lock_wait_us") * 1000;
    let worst = s.inversion_totals.max_ns;
    assert!(worst <= lock_wait, "{worst} > {lock_wait}");
    assert_close("worst inversion", worst, lock_wait, 2_500_000);
    assert_eq!(s.inversion_totals.count, s.inversions.len() as u64);
    assert!(s.boosts.is_empty(), "{:?}", s.boosts);
    assert_markers_match_workload(&s, 16);
    eprintln!(
        "bad: {} inversions, worst {worst} ns, total {} ns",
        s.inversions.len(),
        s.inversion_totals.total_ns
    );
}

#[test]
fn fixed_run_has_no_inversion_and_shows_the_boost() {
    let s = summary("fixed");
    assert!(s.run_start.as_deref().unwrap().contains("mode=fixed"));
    assert!(s.inversions.is_empty(), "{:?}", s.inversions);
    assert_eq!(s.boosts.len(), 40);
    assert_eq!(s.unresolved_mutex_waits, 0);
    for boost in &s.boosts {
        assert_eq!((boost.owner.tid, boost.owner.priority), (2, 30));
        assert_eq!((boost.waiter.tid, boost.from_priority), (4, 10));
    }
    assert_markers_match_workload(&s, 0);
    eprintln!("fixed: {} boosts", s.boosts.len());
}

#[test]
fn sem_run_shows_stalls_and_no_mutex_inversion() {
    let s = summary("sem");
    assert!(s.run_start.as_deref().unwrap().contains("lock=sem"));
    assert!(s.inversions.is_empty(), "{:?}", s.inversions);
    assert!(s.boosts.is_empty(), "{:?}", s.boosts);
    assert_eq!(s.sem_stalls.len(), 13);
    let pid = s.process.as_ref().unwrap().pid;
    let t = |tid, priority| ThreadPrio { pid, tid, priority };
    let sync_p = s.sem_stalls[0].sync_p;
    assert!(sync_p.is_some());
    for stall in &s.sem_stalls {
        assert_eq!((stall.waiter, stall.sync_p), (t(4, 30), sync_p));
        assert_eq!(stall.likely_holder, Some(t(2, 10)));
    }
    // one sub-microsecond slice on CPU 1 ran another process's thread; the
    // rest are medium's bursts on CPU 0, one per deadline miss
    let long: Vec<_> = s
        .sem_stalls
        .iter()
        .filter(|x| x.duration_ns > 1_000_000)
        .collect();
    assert_eq!(long.len(), 12);
    assert!(long.iter().all(|x| x.medium == t(3, 20) && x.cpu == 0));
    let worst = long.iter().map(|x| x.duration_ns).max().unwrap();
    let lock_wait = reported(&s, "max_lock_wait_us") * 1000;
    assert!(worst <= lock_wait, "{worst} > {lock_wait}");
    assert_close("worst stall", worst, lock_wait, 2_500_000);
    assert_markers_match_workload(&s, 12);
    for mode in ["bad", "fixed"] {
        assert!(summary(mode).sem_stalls.is_empty(), "{mode}");
    }
    eprintln!("sem: {} stalls, worst {worst} ns", s.sem_stalls.len());
}

#[test]
fn summary_round_trips_through_serde() {
    let s = summary("bad");
    let text = serde_json::to_string(&s).unwrap();
    assert_eq!(serde_json::from_str::<Summary>(&text).unwrap(), s);
}

#[test]
fn gate_is_the_inversion_checks_then_the_metric_checks() {
    let runs = [summary("bad"), summary("sem")];
    let base = Baseline::new(String::new(), Vec::new(), &runs[..1]);
    let options = GateOptions {
        fail_on_inversion: true,
        ..GateOptions::default()
    };
    let inversions = inversion_checks(&runs);
    let names: Vec<_> = inversions.iter().map(|c| c.name).collect();
    assert_eq!(
        names,
        ["no_inversions", "waits_resolved", "no_sem_stalls"],
        "no metric rows and no baseline needed"
    );
    let mut both = inversions;
    both.extend(metric_checks(&base, &runs, options.max_regress));
    assert_eq!(gate(&base, &runs, &options), both);
}
