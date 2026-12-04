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

//! What threads did over time, as state segments. [`SegmentTracker`] is the
//! one place that turns thread events into segments; the Perfetto export
//! maps them to slices and [`LaneBuilder`] cuts the swimlanes of a timeline
//! view from them. Only each thread's latest state is kept, so memory is the
//! threads plus the segments a caller keeps.

use crate::fast_map::FastMap;
use crate::timeline::{ThreadKey, Timeline};
use ichnos_kev::{Event, ThreadState};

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

/// Each thread's open state, closed by the thread's next state event.
/// `Dead` opens nothing: it is a thread's last event, and the kernel logs
/// nothing when the zombie is joined or freed, so the trace gives it no end.
/// Cloning it saves the state, to cut lanes later from that point on.
#[derive(Debug, Default, Clone)]
pub struct SegmentTracker {
    timeline: Timeline,
    open: FastMap<ThreadKey, Segment>,
    last_ns: u64,
}

impl SegmentTracker {
    /// Applies one event (in time order); returns the segment it closed.
    /// Apply and outcome in one call: the segment is only known at this event.
    pub fn push(&mut self, event: &Event) -> Option<(ThreadKey, Segment)> {
        self.last_ns = event.time.ns;
        let t = self.timeline.apply(event)?;
        let now = t.time_ns;
        let closed = self.open.remove(&t.key).map(|seg| {
            let seg = Segment { end_ns: now, ..seg };
            (t.key, seg)
        });
        if t.to != ThreadState::Dead {
            let seg = Segment {
                start_ns: now,
                end_ns: now,
                state: t.to,
                priority: t.priority,
                cpu: t.cpu,
            };
            self.open.insert(t.key, seg);
        }
        closed
    }

    /// Ends every open state at `end_ns`, in thread order.
    pub fn close_open(&mut self, end_ns: u64) -> Vec<(ThreadKey, Segment)> {
        let mut open: Vec<_> = self.open.drain().collect();
        open.sort_by_key(|(key, _)| *key);
        for (_, seg) in &mut open {
            seg.end_ns = end_ns;
        }
        open
    }

    /// Thread and process facts so far: names, priorities, who runs where.
    pub fn timeline(&self) -> &Timeline {
        &self.timeline
    }
}

/// Builds lanes from events pushed in time order; [`LaneBuilder::push`]
/// says when the window has passed so the caller can stop reading.
#[derive(Debug)]
pub struct LaneBuilder {
    from_ns: u64,
    to_ns: u64,
    lanes: Vec<Lane>,
    /// Each key's first lane; a key given twice gets that lane's copy.
    lane_of: FastMap<ThreadKey, usize>,
    segments: SegmentTracker,
    /// The latest event time read, the first one past the window included:
    /// that event shows the open states lasted to the window end.
    last_ns: u64,
}

impl LaneBuilder {
    /// One lane per key, in the order given, for `[from_ns, to_ns]`.
    pub fn new(from_ns: u64, to_ns: u64, keys: &[ThreadKey]) -> Self {
        Self::from_state(from_ns, to_ns, keys, SegmentTracker::default())
    }

    /// As [`LaneBuilder::new`], going on from `segments`, the state after
    /// the events before the ones pushed next.
    pub fn from_state(
        from_ns: u64,
        to_ns: u64,
        keys: &[ThreadKey],
        segments: SegmentTracker,
    ) -> Self {
        let mut lane_of = FastMap::default();
        for (i, &key) in keys.iter().enumerate().rev() {
            lane_of.insert(key, i);
        }
        Self {
            from_ns,
            to_ns,
            lane_of,
            lanes: keys
                .iter()
                .map(|&key| Lane {
                    key,
                    segments: Vec::new(),
                })
                .collect(),
            last_ns: segments.last_ns,
            segments,
        }
    }

    /// Applies one event; returns `false` once an event lies past the
    /// window, which is then not applied. Apply and outcome in one call, on
    /// purpose: the reader stops at the window end without a second query.
    pub fn push(&mut self, event: &Event) -> bool {
        self.last_ns = event.time.ns;
        if self.last_ns > self.to_ns {
            return false;
        }
        if let Some((key, seg)) = self.segments.push(event) {
            self.add(key, seg);
        }
        true
    }

    /// The lanes, each open state ending at the window end or at the last
    /// event seen, whichever is first.
    pub fn finish(mut self) -> Vec<Lane> {
        let end = self.to_ns.min(self.last_ns);
        for (key, seg) in self.segments.close_open(end) {
            self.add(key, seg);
        }
        for i in 0..self.lanes.len() {
            let first = self.lane_of[&self.lanes[i].key];
            if first != i {
                self.lanes[i].segments = self.lanes[first].segments.clone();
            }
        }
        self.lanes
    }

    /// Clips `seg` to the window and appends it to `key`'s lanes, merging
    /// with the previous segment when nothing changed: drawn, they look alike.
    fn add(&mut self, key: ThreadKey, seg: Segment) {
        let start_ns = seg.start_ns.max(self.from_ns);
        let end_ns = seg.end_ns.min(self.to_ns);
        if end_ns <= start_ns {
            return;
        }
        let Some(&i) = self.lane_of.get(&key) else {
            return;
        };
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
