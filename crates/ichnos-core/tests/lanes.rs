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

//! Swimlane segments from hand-made events and from the bad-mode capture.

mod common;

use common::{key, thread, PID};
use ichnos_core::{analyze, Config, Lane, LaneBuilder, Segment, SegmentTracker, ThreadKey};
use ichnos_kev::{Event, SortedReader, ThreadState};
use ThreadState::{Mutex, NanoSleep, Ready, Running};

/// The lanes of `keys` inside `[from_ns, to_ns]`, driven as the viewer
/// drives the builder: stops consuming `events` at the first one past the window.
fn lanes(
    events: impl IntoIterator<Item = Event>,
    from_ns: u64,
    to_ns: u64,
    keys: &[ThreadKey],
) -> Vec<Lane> {
    let mut builder = LaneBuilder::new(from_ns, to_ns, keys);
    for event in events {
        if !builder.push(&event) {
            break;
        }
    }
    builder.finish()
}

fn seg(start_us: u64, end_us: u64, state: ThreadState, priority: u32) -> Segment {
    Segment {
        start_ns: start_us * 1000,
        end_ns: end_us * 1000,
        state,
        priority: Some(priority),
        cpu: 0,
    }
}

#[test]
fn state_before_the_window_carries_in_and_segments_are_clipped() {
    let events = vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(100, 0, PID, 2, Ready, 10),
        thread(100, 0, PID, 4, Running, 30),
        thread(120, 0, PID, 4, Mutex, 30),
        thread(120, 0, PID, 3, Running, 20),
        // repeated state: one segment
        thread(300, 0, PID, 3, Running, 20),
        thread(5120, 0, PID, 3, NanoSleep, 20),
        thread(5120, 0, PID, 2, Running, 30),
        thread(5300, 0, PID, 2, Ready, 30),
    ];
    let got = lanes(events, 110_000, 5_200_000, &[key(4), key(2), key(3)]);
    assert_eq!(
        got[0].segments,
        vec![seg(110, 120, Running, 30), seg(120, 5200, Mutex, 30)]
    );
    // the boost shows as a new segment at the new priority
    assert_eq!(
        got[1].segments,
        vec![seg(110, 5120, Ready, 10), seg(5120, 5200, Running, 30)]
    );
    assert_eq!(
        got[2].segments,
        vec![seg(120, 5120, Running, 20), seg(5120, 5200, NanoSleep, 20)]
    );
    assert_eq!(got[2].key, key(3));
}

#[test]
fn stops_at_the_first_event_past_the_window() {
    let mut events = vec![
        thread(0, 1, PID, 2, Running, 10),
        thread(50, 1, PID, 2, Ready, 10),
        thread(200, 1, PID, 2, Running, 10),
        thread(300, 1, PID, 2, Ready, 10),
    ]
    .into_iter();
    let got = lanes(events.by_ref(), 20_000, 100_000, &[key(2)]);
    let mut want = seg(20, 50, Running, 10);
    want.cpu = 1;
    let ready = Segment {
        start_ns: 50_000,
        end_ns: 100_000,
        state: Ready,
        ..want
    };
    assert_eq!(got[0].segments, vec![want, ready]);
    // the event at 200 us was taken and dropped, 300 us is left
    assert_eq!(events.count(), 1);
}

#[test]
fn untracked_unseen_and_unprioritised_threads() {
    let mut narrow = thread(10, 0, PID, 5, Running, 0);
    if let ichnos_kev::EventKind::Thread(t) = &mut narrow.kind {
        t.sched = None;
    }
    let events = vec![narrow, thread(20, 0, PID, 9, Running, 50)];
    let got = lanes(events, 0, 40_000, &[key(5), key(6)]);
    // the trace ends at 20 us, so the lane does too; no priority known
    assert_eq!(got[0].segments.len(), 1);
    assert_eq!(got[0].segments[0].end_ns, 20_000);
    assert_eq!(got[0].segments[0].priority, None);
    assert!(got[1].segments.is_empty());
    assert!(lanes(Vec::<Event>::new(), 0, 10, &[key(5)])[0]
        .segments
        .is_empty());
}

/// Time `lane` spends in `state` inside `[from, to]`.
fn time_in(lane: &Lane, state: ThreadState, from: u64, to: u64) -> u64 {
    let lane = lane.segments.iter().filter(|s| s.state == state);
    lane.map(|s| s.end_ns.min(to).saturating_sub(s.start_ns.max(from)))
        .sum()
}

#[test]
fn bad_capture_first_inversion_shows_the_three_threads() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/inversion-bad.kev"
    );
    let reader = SortedReader::from_path(path).unwrap();
    let header = reader.header().clone();
    let summary = analyze(&header, reader.map(|e| e.unwrap()), &Config::default()).unwrap();
    let inv = &summary.inversions[0];
    let (from, to) = (inv.start_ns, inv.start_ns + inv.duration_ns);
    let k = |t: &ichnos_core::ThreadPrio| ThreadKey {
        pid: t.pid,
        tid: t.tid,
    };
    let keys = [k(&inv.waiter), k(&inv.owner), k(&inv.medium)];
    let events = SortedReader::from_path(path).unwrap().map(|e| e.unwrap());
    let got = lanes(events, from, to, &keys);
    let span = to - from;
    assert_eq!(time_in(&got[0], Mutex, from, to), span, "{:?}", got[0]);
    let ready = time_in(&got[1], Ready, from, to);
    assert!(ready * 2 > span, "owner ready {ready} of {span}");
    assert_eq!(time_in(&got[1], Running, from, to), 0, "{:?}", got[1]);
    let ran = time_in(&got[2], Running, from, to);
    // medium_ns also counts other medium threads, so it can exceed this lane
    assert!(ran * 10 >= span * 9, "medium ran {ran} of {span}");
    assert!(ran <= inv.medium_ns, "medium ran {ran} > {}", inv.medium_ns);
}

#[test]
fn a_key_given_twice_gets_the_same_lane_twice_and_unknown_keys_stay_empty() {
    let events = vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(40, 0, PID, 2, Ready, 10),
        thread(40, 0, PID, 3, Running, 20),
    ];
    let got = lanes(
        events.clone(),
        0,
        100_000,
        &[key(2), key(3), key(2), key(9)],
    );
    let once = lanes(events, 0, 100_000, &[key(2), key(3)]);
    assert_eq!(got[..2], once[..]);
    assert_eq!(got[2], once[0]);
    assert_eq!(got[3].key, key(9));
    assert!(got[3].segments.is_empty());
}

#[test]
fn a_lane_ends_at_the_thread_dead_event() {
    let events = vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(40, 0, PID, 2, ThreadState::Dead, 10),
        thread(90, 0, PID, 3, Running, 20),
    ];
    let got = lanes(events, 0, 100_000, &[key(2)]);
    assert_eq!(got[0].segments, vec![seg(0, 40, Running, 10)]);
}

/// The lanes of `keys` in `[from, to]` from the state after `events[..cut]`.
fn lanes_from(events: &[Event], cut: usize, from: u64, to: u64, keys: &[ThreadKey]) -> Vec<Lane> {
    let mut state = SegmentTracker::default();
    for event in &events[..cut] {
        state.push(event);
    }
    let mut builder = LaneBuilder::from_state(from, to, keys, state.clone());
    for event in &events[cut..] {
        if !builder.push(event) {
            break;
        }
    }
    builder.finish()
}

#[test]
fn lanes_from_a_saved_state_match_lanes_read_from_the_start() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/inversion-bad.kev"
    );
    let events: Vec<Event> = SortedReader::from_path(path)
        .unwrap()
        .map(|e| e.unwrap())
        .collect();
    let header = SortedReader::from_path(path).unwrap().header().clone();
    let summary = analyze(&header, events.clone(), &Config::default()).unwrap();
    let inv = summary.inversions.last().unwrap();
    let (from, to) = (inv.start_ns, inv.start_ns + inv.duration_ns);
    let keys: Vec<ThreadKey> = [inv.waiter, inv.owner, inv.medium]
        .iter()
        .map(|t| t.key())
        .collect();
    let want = lanes(events.clone(), from, to, &keys);
    let before = events.iter().filter(|e| e.time.ns <= from).count();
    for cut in [0, before / 2, before] {
        assert_eq!(lanes_from(&events, cut, from, to, &keys), want, "cut {cut}");
    }
    // a state saved at the last event still ends its open states there
    let end = events.last().unwrap().time.ns;
    let tail = lanes(events.clone(), end - 1_000_000, end + 1, &keys);
    assert_eq!(
        lanes_from(&events, events.len(), end - 1_000_000, end + 1, &keys),
        tail
    );
}
