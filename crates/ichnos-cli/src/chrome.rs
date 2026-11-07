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

use ichnos_core::Inversion;
use ichnos_kev::{Event, EventKind, ProcessEvent, ThreadState, UserData};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;

/// The fake process that holds the inversions track.
pub const INVERSIONS_PID: u32 = 0x7fff_ffff;

/// One trace event of the Chrome format; `ts` and `dur` in microseconds.
#[derive(Debug, Serialize)]
pub struct Record {
    pub name: String,
    pub ph: &'static str,
    pub ts: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dur: Option<f64>,
    pub pid: u32,
    pub tid: u32,
    /// Instant scope; `g` (global) when the writing thread is unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub s: Option<&'static str>,
    pub args: Value,
}

type Key = (u32, u32);

/// A thread state that has begun and not yet ended.
struct Open {
    state: ThreadState,
    start_ns: u64,
    cpu: u8,
    priority: Option<u32>,
}

#[derive(Default)]
struct Seen {
    name: Option<String>,
    priority: Option<u32>,
}

#[derive(Default)]
pub struct ChromeMapper {
    origin: Option<u64>,
    last_ns: u64,
    open: HashMap<Key, Open>,
    threads: HashMap<Key, Seen>,
    processes: HashMap<u32, String>,
    running: Vec<Option<Key>>,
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
        match &event.kind {
            EventKind::Thread(t) => {
                let key = (t.pid, t.tid);
                if let Some(open) = self.open.remove(&key) {
                    out.push(self.slice(key, open, now));
                }
                let seen = self.threads.entry(key).or_default();
                if let Some(sched) = t.sched {
                    seen.priority = Some(sched.priority);
                }
                let priority = seen.priority;
                for slot in self.running.iter_mut().filter(|s| **s == Some(key)) {
                    *slot = None;
                }
                if t.state == ThreadState::Running {
                    let cpu = usize::from(event.cpu);
                    if self.running.len() <= cpu {
                        self.running.resize(cpu + 1, None);
                    }
                    self.running[cpu] = Some(key);
                }
                if t.state != ThreadState::Dead {
                    let open = Open {
                        state: t.state,
                        start_ns: now,
                        cpu: event.cpu,
                        priority,
                    };
                    self.open.insert(key, open);
                }
            }
            EventKind::Process(ProcessEvent::ThreadName { pid, tid, name }) => {
                self.threads.entry((*pid, *tid)).or_default().name = Some(name.clone());
            }
            EventKind::Process(ProcessEvent::CreateName { pid, name, .. }) => {
                self.processes.insert(*pid, name.clone());
            }
            EventKind::User(data) => {
                // user events carry no thread id: they belong to the thread on their CPU
                let writer = self.running.get(usize::from(event.cpu)).copied().flatten();
                let ((pid, tid), s) = writer.map_or(((0, 0), Some("g")), |k| (k, Some("t")));
                let args = match data {
                    UserData::Pair(d0, d1) => json!({ "d0": d0, "d1": d1 }),
                    UserData::Text(text) => json!({ "text": text }),
                    UserData::Words(words) => json!({ "words": words }),
                };
                out.push(Record {
                    name: marker_name(event.code),
                    ph: "i",
                    ts: self.us(now),
                    dur: None,
                    pid,
                    tid,
                    s,
                    args,
                });
            }
            _ => {}
        }
    }

    fn slice(&self, (pid, tid): Key, open: Open, end_ns: u64) -> Record {
        Record {
            name: open.state.name().to_owned(),
            ph: "X",
            ts: self.us(open.start_ns),
            dur: Some(end_ns.saturating_sub(open.start_ns) as f64 / 1000.0),
            pid,
            tid,
            s: None,
            args: json!({ "cpu": open.cpu, "priority": open.priority }),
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
                name: "priority inversion".to_owned(),
                ph: "X",
                ts: self.us(inv.start_ns),
                dur: Some(inv.duration_ns as f64 / 1000.0),
                pid: INVERSIONS_PID,
                tid: INVERSIONS_PID,
                s: None,
                args: json!({
                    "mutex": format!("{:#x}", inv.sync_p),
                    "waiter": inv.waiter,
                    "owner": inv.owner,
                    "medium": inv.medium,
                    "medium_cpu": inv.cpu,
                    "duration_us": inv.duration_ns as f64 / 1000.0,
                }),
            });
        }
        out.push(meta(
            "process_name",
            INVERSIONS_PID,
            0,
            "ichnos: inversions",
        ));
        let mut threads: Vec<_> = self.threads.into_iter().collect();
        threads.sort_by_key(|(key, _)| *key);
        for ((pid, tid), seen) in threads {
            let mut name = seen
                .name
                .map_or(format!("tid {tid}"), |n| format!("{n} (tid {tid})"));
            if let Some(p) = seen.priority {
                name.push_str(&format!(" prio {p}"));
            }
            out.push(meta("thread_name", pid, tid, &name));
        }
        let mut processes: Vec<_> = self.processes.into_iter().collect();
        processes.sort();
        for (pid, name) in processes {
            out.push(meta("process_name", pid, 0, &name));
        }
        out
    }
}

fn meta(kind: &str, pid: u32, tid: u32, name: &str) -> Record {
    Record {
        name: kind.to_owned(),
        ph: "M",
        ts: 0.0,
        dur: None,
        pid,
        tid,
        s: None,
        args: json!({ "name": name }),
    }
}

/// Names from the workload's marker table (qnx/README.md).
fn marker_name(code: u16) -> String {
    let known = match code {
        1 => "run start",
        2 => "run summary",
        10 => "loop start",
        11 => "loop end",
        12 => "deadline miss",
        20 => "lock request",
        21 => "lock acquired",
        22 => "lock released",
        n => return format!("user event {n}"),
    };
    known.to_owned()
}

#[cfg(test)]
#[path = "chrome_tests.rs"]
mod tests;
