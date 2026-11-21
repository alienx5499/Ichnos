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

//! What a few threads did inside a time window, as state segments: the
//! swimlanes of a timeline view. Only the tracked threads' latest state is
//! kept before the window, so memory is the tracked threads plus segments.

use crate::timeline::ThreadKey;
use ichnos_kev::{Event, EventKind, ThreadState};

/// A stretch of time one thread spent in one state at one priority, drawn in
/// a swimlane. Not a run `Slice`, which is a cut of a run judged by a finder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub start_ns: u64,
    pub end_ns: u64,
    pub state: ThreadState,
    /// `None` until a wide-mode event shows it, as in the timeline.
    pub priority: Option<u32>,
    /// The CPU that recorded the change; for `Running`, where it ran.
    pub cpu: u8,
}

/// One thread's segments, in time order and without overlap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lane {
    pub key: ThreadKey,
    pub segments: Vec<Segment>,
}

/// Builds lanes from events pushed in time order; [`LaneBuilder::push`]
/// says when the window has passed so the caller can stop reading.
#[derive(Debug)]
pub struct LaneBuilder {
    from_ns: u64,
    to_ns: u64,
    lanes: Vec<Lane>,
    /// The open state of each lane, the segment it will become.
    open: Vec<Option<Segment>>,
    /// The latest event time read, the first one past the window included:
    /// that event shows the open states lasted to the window end.
    last_ns: u64,
}

impl LaneBuilder {
    /// One lane per key, in the order given, for `[from_ns, to_ns]`.
    pub fn new(from_ns: u64, to_ns: u64, keys: &[ThreadKey]) -> Self {
        Self {
            from_ns,
            to_ns,
            lanes: keys
                .iter()
                .map(|&key| Lane {
                    key,
                    segments: Vec::new(),
                })
                .collect(),
            open: vec![None; keys.len()],
            last_ns: 0,
        }
    }

    /// Applies one event; returns `false` once an event lies past the
    /// window, which is then not applied. Apply and outcome in one call, on
    /// purpose: the reader stops at the window end without a second query.
    pub fn push(&mut self, event: &Event) -> bool {
        let now = event.time.ns;
        self.last_ns = now;
        if now > self.to_ns {
            return false;
        }
        let EventKind::Thread(t) = &event.kind else {
            return true;
        };
        let key = ThreadKey {
            pid: t.pid,
            tid: t.tid,
        };
        for i in 0..self.lanes.len() {
            if self.lanes[i].key != key {
                continue;
            }
            let before = self.open[i].take();
            let priority = t
                .sched
                .map(|s| s.priority)
                .or(before.and_then(|s| s.priority));
            if let Some(seg) = before {
                self.close(i, seg, now);
            }
            self.open[i] = Some(Segment {
                start_ns: now,
                end_ns: now,
                state: t.state,
                priority,
                cpu: event.cpu,
            });
        }
        true
    }

    /// The lanes, each open state ending at the window end or at the last
    /// event seen, whichever is first.
    pub fn finish(mut self) -> Vec<Lane> {
        let end = self.to_ns.min(self.last_ns);
        for i in 0..self.lanes.len() {
            if let Some(seg) = self.open[i].take() {
                self.close(i, seg, end);
            }
        }
        self.lanes
    }

    /// Ends `seg` at `end_ns`, clips it to the window and appends it,
    /// merging with the previous segment when nothing changed.
    fn close(&mut self, i: usize, seg: Segment, end_ns: u64) {
        let start_ns = seg.start_ns.max(self.from_ns);
        let end_ns = end_ns.min(self.to_ns);
        if end_ns <= start_ns {
            return;
        }
        let segments = &mut self.lanes[i].segments;
        match segments.last_mut() {
            Some(last)
                if last.end_ns == start_ns
                    && (last.state, last.priority, last.cpu)
                        == (seg.state, seg.priority, seg.cpu) =>
            {
                last.end_ns = end_ns;
            }
            _ => segments.push(Segment {
                start_ns,
                end_ns,
                ..seg
            }),
        }
    }
}

/// The lanes of `keys` inside `[from_ns, to_ns]`; stops consuming `events`
/// at the first one past the window.
pub fn lanes(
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
