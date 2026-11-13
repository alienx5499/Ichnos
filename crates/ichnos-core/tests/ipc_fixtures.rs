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

//! The QEMU captures of `ichnos-demo --lock ipc` (qnx/README.md): with a
//! fixed-priority channel medium preempts the server while high is blocked
//! on it; with inheritance the server runs at high's priority instead.

use ichnos_core::{analyze, Config, Summary, ThreadPrio};
use ichnos_kev::SortedReader;

fn summary(name: &str) -> Summary {
    let path = format!(
        "{}/../../fixtures/inversion-{name}.kev",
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
    value.unwrap().parse().unwrap()
}

fn threads(s: &Summary) -> impl Fn(u32, u32) -> ThreadPrio {
    let pid = s.process.as_ref().unwrap().pid;
    move |tid, priority| ThreadPrio { pid, tid, priority }
}

#[test]
fn fixed_priority_channel_shows_message_passing_inversions() {
    let s = summary("ipc-bad");
    assert!(s.run_start.as_deref().unwrap().contains("lock=ipc"));
    assert!(s.run_start.as_deref().unwrap().contains("mode=bad"));
    assert!(s.inversions.is_empty() && s.sem_stalls.is_empty());
    assert!(s.ipc_boosts.is_empty(), "{:?}", s.ipc_boosts);
    assert_eq!(s.ipc_inversions.len(), 74);
    let t = threads(&s);
    for found in &s.ipc_inversions {
        assert_eq!((found.client, found.server), (t(4, 30), t(2, 10)));
        assert_eq!(
            (found.chid, found.coid, found.cpu),
            (Some(1), Some(0x4000_0001), 0)
        );
    }
    // medium's bursts, one per deadline miss but one that just made it; the
    // rest are short pieces of other processes' priority 21 threads
    let long: Vec<_> = (s.ipc_inversions.iter())
        .filter(|x| x.duration_ns > 1_000_000)
        .collect();
    assert_eq!(long.len(), 71);
    assert!(long.iter().all(|x| x.medium == t(3, 20)));
    let worst = long.iter().map(|x| x.duration_ns).max().unwrap();
    let wait = reported(&s, "max_lock_wait_us") * 1000;
    assert!(
        worst <= wait && wait - worst < 2_500_000,
        "{worst} vs {wait}"
    );
    assert_eq!(s.markers.deadline_misses, reported(&s, "misses"));
    assert_eq!(s.markers.deadline_misses, 72);
    assert!(s.ipc_waits > 0);
    eprintln!("ipc-bad: {} inversions, worst {worst} ns", long.len());
}

#[test]
fn inheriting_channel_shows_the_server_boosted_and_no_inversion() {
    let s = summary("ipc-fixed");
    assert!(s.run_start.as_deref().unwrap().contains("mode=fixed"));
    assert!(s.ipc_inversions.is_empty(), "{:?}", s.ipc_inversions);
    let t = threads(&s);
    // QNX leaves the server at the inherited priority between messages, so
    // only the first message shows the raise from its own priority
    assert_eq!(s.ipc_boosts.len(), 1);
    let boost = &s.ipc_boosts[0];
    assert_eq!((boost.server, boost.from_priority), (t(2, 30), 10));
    assert_eq!((boost.client, boost.chid), (t(4, 30), Some(1)));
    assert_eq!(s.markers.deadline_misses, 0);
    assert!(s.ipc_waits > 0);
}

#[test]
fn mutex_and_sem_runs_have_no_message_passing_findings() {
    for name in ["bad", "fixed", "sem"] {
        let s = summary(name);
        assert!(
            s.ipc_inversions.is_empty(),
            "{name}: {:?}",
            s.ipc_inversions
        );
        assert!(s.ipc_boosts.is_empty(), "{name}: {:?}", s.ipc_boosts);
        assert_eq!(s.ipc_waits, 0, "{name}");
    }
}
