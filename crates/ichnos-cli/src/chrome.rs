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

//! Maps trace events to Chrome Trace Event Format records (the JSON that
//! ui.perfetto.dev and chrome://tracing open). Each thread state becomes a
//! slice on the thread's track, closed by the thread's next state event.

use crate::describe::{marker_name, prio_suffix};
use ichnos_core::{MarkerSchema, Segment, SegmentTracker, ThreadKey};
use ichnos_kev::{Event, EventKind, UserData};
use serde::Serialize;
use std::borrow::Cow;

#[path = "chrome_findings.rs"]
pub mod findings;
use findings::{Findings, IpcArgs, MutexArgs, SemArgs};

/// The fake process that holds the inversions track.
pub const INVERSIONS_PID: u32 = 0x7fff_ffff;

/// One trace event of the Chrome format; `ts` and `dur` in microseconds.
#[derive(Debug, Serialize)]
pub struct Record {
    pub name: Cow<'static, str>,
    pub ph: &'static str,
    pub ts: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dur: Option<f64>,
    pub pid: u32,
    pub tid: u32,
    /// Instant scope; `g` (global) when the writing thread is unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub s: Option<&'static str>,
    pub args: Args,
}

/// A record's `args` object; fields in name order, as the format's
/// viewers and earlier exports list them.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Args {
    State { cpu: u8, priority: Option<u32> },
    Pair { d0: u32, d1: u32 },
    Text { text: String },
    Words { words: Vec<u32> },
    Name { name: String },
    Mutex(MutexArgs),
    Ipc(IpcArgs),
    Sem(SemArgs),
}

#[derive(Default)]
pub struct ChromeMapper {
    markers: MarkerSchema,
    origin: Option<u64>,
    last_ns: u64,
    segments: SegmentTracker,
}

impl ChromeMapper {
    /// Names user events by `markers`.
    pub fn new(markers: MarkerSchema) -> Self {
        Self {
            markers,
            ..Self::default()
        }
    }

    fn us(&self, ns: u64) -> f64 {
        crate::units::ns_as_us(ns.saturating_sub(self.origin.unwrap_or(ns)))
    }

    /// Appends the records `event` completes; events must be in time order.
    pub fn push(&mut self, event: &Event, out: &mut Vec<Record>) {
        let now = event.time.ns;
        self.origin.get_or_insert(now);
        self.last_ns = self.last_ns.max(now);
        if let Some((key, seg)) = self.segments.push(event) {
            out.push(self.slice(key, seg));
        }
        let EventKind::User(data) = &event.kind else {
            return;
        };
        // user events carry no thread id: they belong to the thread on their CPU
        let writer = self.segments.timeline().running_on(event.cpu);
        let (pid, tid, s) = writer.map_or((0, 0, "g"), |k| (k.pid, k.tid, "t"));
        let args = match data {
            UserData::Pair(d0, d1) => Args::Pair { d0: *d0, d1: *d1 },
            UserData::Text(text) => Args::Text { text: text.clone() },
            UserData::Words(words) => Args::Words {
                words: words.clone(),
            },
        };
        out.push(Record {
            name: user_event_name(self.markers, event.code),
            ph: "i",
            ts: self.us(now),
            dur: None,
            pid,
            tid,
            s: Some(s),
            args,
        });
    }

    fn slice(&self, key: ThreadKey, seg: Segment) -> Record {
        Record {
            name: Cow::Borrowed(seg.state.name()),
            ph: "X",
            ts: self.us(seg.start_ns),
            dur: Some(crate::units::ns_as_us(
                seg.end_ns.saturating_sub(seg.start_ns),
            )),
            pid: key.pid,
            tid: key.tid,
            s: None,
            args: Args::State {
                cpu: seg.cpu,
                priority: seg.priority,
            },
        }
    }

    /// Closes the states still open at the last event, then adds the
    /// findings' slices and the name metadata, one per process and thread.
    pub fn finish(mut self, findings: &Findings) -> Vec<Record> {
        let mut out = Vec::new();
        for (key, seg) in self.segments.close_open(self.last_ns) {
            out.push(self.slice(key, seg));
        }
        findings::push(findings, |ns| self.us(ns), &mut out);
        let timeline = self.segments.timeline();
        let mut threads: Vec<_> = timeline.threads().collect();
        threads.sort_by_key(|(key, _)| **key);
        for (key, info) in threads {
            let tid = key.tid;
            let name = info
                .name
                .as_ref()
                .map_or(format!("tid {tid}"), |n| format!("{n} (tid {tid})"))
                + &prio_suffix(info.priority);
            out.push(meta("thread_name", key.pid, tid, name));
        }
        let mut processes: Vec<_> = timeline.process_names().collect();
        processes.sort();
        for (pid, name) in processes {
            out.push(meta("process_name", pid, 0, name.to_owned()));
        }
        out
    }
}

fn meta(kind: &'static str, pid: u32, tid: u32, name: String) -> Record {
    Record {
        name: Cow::Borrowed(kind),
        ph: "M",
        ts: 0.0,
        dur: None,
        pid,
        tid,
        s: None,
        args: Args::Name { name },
    }
}

/// The marker's name, else the bare code.
fn user_event_name(markers: MarkerSchema, code: u16) -> Cow<'static, str> {
    markers.marker(code).map_or_else(
        || Cow::Owned(format!("user event {code}")),
        |m| Cow::Borrowed(marker_name(m)),
    )
}

#[cfg(test)]
#[path = "chrome_tests.rs"]
mod tests;
