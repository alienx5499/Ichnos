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

use ichnos_core::{Inversion, Marker, ThreadKey, Timeline};
use ichnos_kev::{Event, EventKind, ThreadState, UserData};
use serde::Serialize;
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::HashMap;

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
    State {
        cpu: u8,
        priority: Option<u32>,
    },
    Pair {
        d0: u32,
        d1: u32,
    },
    Text {
        text: String,
    },
    Words {
        words: Vec<u32>,
    },
    Name {
        name: String,
    },
    /// Rare records whose fields are built as JSON.
    Json(Value),
}

/// A thread state that has begun and not yet ended.
struct Open {
    state: ThreadState,
    start_ns: u64,
    cpu: u8,
    priority: Option<u32>,
}

#[derive(Default)]
pub struct ChromeMapper {
    origin: Option<u64>,
    last_ns: u64,
    timeline: Timeline,
    open: HashMap<ThreadKey, Open>,
}

impl ChromeMapper {
    fn us(&self, ns: u64) -> f64 {
        ns.saturating_sub(self.origin.unwrap_or(ns)) as f64 / 1000.0
    }

    /// Appends the records `event` completes; events must be in time order.
    pub fn push(&mut self, event: &Event, out: &mut Vec<Record>) {
        let now = event.time.ns;
        self.origin.get_or_insert(now);
        self.last_ns = self.last_ns.max(now);
        if let Some(t) = self.timeline.apply(event) {
            if let Some(open) = self.open.remove(&t.key) {
                out.push(self.slice(t.key, open, now));
            }
            if t.to != ThreadState::Dead {
                let open = Open {
                    state: t.to,
                    start_ns: now,
                    cpu: t.cpu,
                    priority: t.priority,
                };
                self.open.insert(t.key, open);
            }
            return;
        }
        let EventKind::User(data) = &event.kind else {
            return;
        };
        // user events carry no thread id: they belong to the thread on their CPU
        let writer = self.timeline.running_on(event.cpu);
        let (pid, tid, s) = writer.map_or((0, 0, "g"), |k| (k.pid, k.tid, "t"));
        let args = match data {
            UserData::Pair(d0, d1) => Args::Pair { d0: *d0, d1: *d1 },
            UserData::Text(text) => Args::Text { text: text.clone() },
            UserData::Words(words) => Args::Words {
                words: words.clone(),
            },
        };
        out.push(Record {
            name: marker_name(event.code),
            ph: "i",
            ts: self.us(now),
            dur: None,
            pid,
            tid,
            s: Some(s),
            args,
        });
    }

    fn slice(&self, key: ThreadKey, open: Open, end_ns: u64) -> Record {
        Record {
            name: Cow::Borrowed(open.state.name()),
            ph: "X",
            ts: self.us(open.start_ns),
            dur: Some(end_ns.saturating_sub(open.start_ns) as f64 / 1000.0),
            pid: key.pid,
            tid: key.tid,
            s: None,
            args: Args::State {
                cpu: open.cpu,
                priority: open.priority,
            },
        }
    }

    /// Closes the states still open at the last event, then adds the
    /// inversion slices and the name metadata, one per process and thread.
    pub fn finish(mut self, inversions: &[Inversion]) -> Vec<Record> {
        let mut out = Vec::new();
        let mut open: Vec<_> = self.open.drain().collect();
        open.sort_by_key(|(key, _)| *key);
        for (key, state) in open {
            out.push(self.slice(key, state, self.last_ns));
        }
        for inv in inversions {
            out.push(Record {
                name: Cow::Borrowed("priority inversion"),
                ph: "X",
                ts: self.us(inv.start_ns),
                dur: Some(inv.duration_ns as f64 / 1000.0),
                pid: INVERSIONS_PID,
                tid: INVERSIONS_PID,
                s: None,
                args: Args::Json(json!({
                    "mutex": format!("{:#x}", inv.sync_p),
                    "waiter": inv.waiter,
                    "owner": inv.owner,
                    "medium": inv.medium,
                    "medium_cpu": inv.cpu,
                    "duration_us": inv.duration_ns as f64 / 1000.0,
                })),
            });
        }
        out.push(meta(
            "process_name",
            INVERSIONS_PID,
            0,
            "ichnos: inversions".to_owned(),
        ));
        let mut threads: Vec<_> = self.timeline.threads().collect();
        threads.sort_by_key(|(key, _)| **key);
        for (key, info) in threads {
            let tid = key.tid;
            let mut name = info
                .name
                .as_ref()
                .map_or(format!("tid {tid}"), |n| format!("{n} (tid {tid})"));
            if let Some(p) = info.priority {
                name.push_str(&format!(" prio {p}"));
            }
            out.push(meta("thread_name", key.pid, tid, name));
        }
        let mut processes: Vec<_> = self.timeline.process_names().collect();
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

/// Names from the workload's marker table (qnx/README.md).
fn marker_name(code: u16) -> Cow<'static, str> {
    Marker::from_code(code).map_or_else(
        || Cow::Owned(format!("user event {code}")),
        |m| Cow::Borrowed(m.name()),
    )
}

#[cfg(test)]
#[path = "chrome_tests.rs"]
mod tests;
