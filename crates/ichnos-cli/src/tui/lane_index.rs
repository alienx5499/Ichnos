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

//! Reading a Timeline's lanes without streaming the trace from its start:
//! the load pass saves reader checkpoints with the segment state, and a
//! Timeline read goes on from the last one before its window.

use crate::load;
use anyhow::{Context, Result};
use ichnos_core::{Analyzer, Config, Lane, LaneBuilder, SegmentTracker, Summary, ThreadKey};
use ichnos_kev::{Checkpoint, SortedReader};
use std::path::Path;

/// Events between saved points at first; the gap doubles whenever
/// [`MAX_MARKS`] are kept, so memory stays bounded on any trace size.
const FIRST_EVERY: u64 = 1 << 16;
const MAX_MARKS: usize = 64;

/// A point of the trace to read on from.
struct Mark {
    /// Time of the last event read before it.
    time_ns: u64,
    at: Checkpoint,
    segments: SegmentTracker,
}

pub struct LaneIndex {
    marks: Vec<Mark>,
    every: u64,
}

/// The trace's summary and its lane index, from one read.
pub fn summarize(path: &Path, config: &Config) -> Result<(Summary, LaneIndex)> {
    summarize_every(path, config, FIRST_EVERY)
}

fn summarize_every(path: &Path, config: &Config, every: u64) -> Result<(Summary, LaneIndex)> {
    let mut reader = load::reader(path)?;
    let header = reader.header().clone();
    let mut analyzer = Analyzer::new(*config);
    let mut index = LaneIndex {
        marks: Vec::new(),
        every,
    };
    let mut segments = SegmentTracker::default();
    let (mut read, mut due) = (0u64, every);
    while let Some(event) = reader.next() {
        let event = load::checked(path, event)?;
        analyzer.push(&event);
        segments.push(&event);
        read += 1;
        if read < due {
            continue;
        }
        // a reader inside an event has no checkpoint: try at the next one
        if let Some(at) = reader.checkpoint() {
            index.add(Mark {
                time_ns: event.time.ns,
                at,
                segments: segments.clone(),
            });
            due = read + index.every;
        }
    }
    Ok((load::finish(analyzer, &header, path)?, index))
}

impl LaneIndex {
    fn add(&mut self, mark: Mark) {
        if self.marks.len() == MAX_MARKS {
            let mut k = 0;
            self.marks.retain(|_| {
                k += 1;
                k % 2 == 0
            });
            self.every *= 2;
        }
        self.marks.push(mark);
    }

    /// The lanes of `keys` in `[from_ns, to_ns]`.
    pub fn lanes(
        &self,
        path: &Path,
        from_ns: u64,
        to_ns: u64,
        keys: &[ThreadKey],
    ) -> Result<Vec<Lane>> {
        Ok(self.read(path, from_ns, to_ns, keys)?.0)
    }

    /// The lanes and how many events were read for them: from the last
    /// mark at or before `from_ns` (its later events are all still to come),
    /// or from the start.
    fn read(
        &self,
        path: &Path,
        from_ns: u64,
        to_ns: u64,
        keys: &[ThreadKey],
    ) -> Result<(Vec<Lane>, u64)> {
        let before = self.marks.partition_point(|m| m.time_ns <= from_ns);
        let (reader, mut lanes) = match before.checked_sub(1).map(|k| &self.marks[k]) {
            Some(mark) => {
                let open = || std::fs::File::open(path);
                let reader = SortedReader::resume(open, &mark.at)
                    .with_context(|| format!("{}: cannot read", path.display()))?;
                let state = mark.segments.clone();
                (reader, LaneBuilder::from_state(from_ns, to_ns, keys, state))
            }
            None => (load::reader(path)?, LaneBuilder::new(from_ns, to_ns, keys)),
        };
        let mut read = 0;
        for event in reader {
            read += 1;
            if !lanes.push(&load::checked(path, event)?) {
                break;
            }
        }
        Ok((lanes.finish(), read))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAD: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/inversion-bad.kev"
    );

    #[test]
    fn a_late_timeline_reads_on_from_a_mark_and_matches_a_full_read() {
        let path = Path::new(BAD);
        let (summary, index) = summarize_every(path, &Config::default(), 256).unwrap();
        assert!(index.marks.len() <= MAX_MARKS && index.every > 256);
        let inv = summary.inversions.last().unwrap();
        let (from, to) = (inv.start_ns, inv.start_ns + inv.duration_ns);
        let keys: Vec<ThreadKey> = [inv.waiter, inv.owner, inv.medium]
            .iter()
            .map(|t| t.key())
            .collect();
        let no_marks = LaneIndex {
            marks: Vec::new(),
            every: 0,
        };
        let (want, read_all) = no_marks.read(path, from, to, &keys).unwrap();
        let (got, read) = index.read(path, from, to, &keys).unwrap();
        assert_eq!(got, want);
        assert!(!want[0].segments.is_empty());
        assert!(read * 4 < read_all, "read {read} of {read_all} events");
    }
}
