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

//! The export and the timeline lanes draw the same thread states.

use super::*;

/// Per thread: (state, start, end, cpu, priority) in ns, equal neighbours
/// merged and empty slices dropped, so both views compare as drawn.
type Drawn = std::collections::BTreeMap<ThreadKey, Vec<(String, u64, u64, u8, Option<u32>)>>;

fn drawn_push(map: &mut Drawn, key: ThreadKey, s: (String, u64, u64, u8, Option<u32>)) {
    let lane = map.entry(key).or_default();
    match lane.last_mut() {
        _ if s.2 <= s.1 => {}
        Some(l) if l.2 == s.1 && (&l.0, l.3, l.4) == (&s.0, s.3, s.4) => l.2 = s.2,
        _ => lane.push(s),
    }
}

/// The export's state slices; the first event must be at time 0.
fn export_drawn(events: &[Event]) -> Drawn {
    let mut map = Drawn::new();
    for r in run(events, &[]).iter().filter(|r| r.ph == "X") {
        let Args::State { cpu, priority } = r.args else {
            continue;
        };
        let ns = |us: f64| (us * 1000.0).round() as u64;
        let start = ns(r.ts);
        let s = (
            r.name.to_string(),
            start,
            start + ns(r.dur.unwrap()),
            cpu,
            priority,
        );
        drawn_push(
            &mut map,
            ThreadKey {
                pid: r.pid,
                tid: r.tid,
            },
            s,
        );
    }
    map
}

/// The timeline lanes of `keys` over the whole trace.
fn lanes_drawn(events: &[Event], keys: &[ThreadKey]) -> Drawn {
    let mut builder = ichnos_core::LaneBuilder::new(0, u64::MAX, keys);
    for event in events {
        builder.push(event);
    }
    let mut map = Drawn::new();
    for lane in builder.finish() {
        for s in lane.segments {
            let seg = (
                s.state.name().to_string(),
                s.start_ns,
                s.end_ns,
                s.cpu,
                s.priority,
            );
            drawn_push(&mut map, lane.key, seg);
        }
    }
    map
}

#[test]
fn export_and_timeline_draw_the_same_states() {
    let events = [
        thread(0, 0, 2, ThreadState::Running, 10),
        thread(10, 0, 2, ThreadState::Running, 10),
        thread(20, 1, 2, ThreadState::Running, 30),
        thread(25, 0, 3, ThreadState::Ready, 20),
        // the dead thread's last event; tid 3 runs on after it
        thread(40, 1, 2, ThreadState::Dead, 30),
        thread(60, 0, 3, ThreadState::Running, 20),
        thread(90, 0, 3, ThreadState::NanoSleep, 20),
    ];
    let keys = [ThreadKey { pid: 7, tid: 2 }, ThreadKey { pid: 7, tid: 3 }];
    assert_eq!(lanes_drawn(&events, &keys), export_drawn(&events));
}

#[test]
fn export_and_timeline_agree_on_a_capture() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/inversion-bad.kev"
    );
    let reader = ichnos_kev::SortedReader::from_path(path).unwrap();
    let mut events: Vec<Event> = reader.map(Result::unwrap).collect();
    let origin = events[0].time.ns;
    for e in &mut events {
        e.time.ns -= origin;
    }
    let export = export_drawn(&events);
    let keys: Vec<ThreadKey> = export.keys().copied().collect();
    let lanes = lanes_drawn(&events, &keys);
    let differ: Vec<_> = keys
        .iter()
        .filter(|k| lanes.get(k) != export.get(k))
        .collect();
    assert!(
        differ.is_empty(),
        "{} of {} threads differ, first {:?}",
        differ.len(),
        keys.len(),
        differ.first()
    );
}
