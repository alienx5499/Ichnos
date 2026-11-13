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

//! Priority inversion through message passing. A QNX server thread runs at
//! the priority of the client whose message it received, unless its channel
//! has `_NTO_CHF_FIXED_PRIORITY`. A client in `SEND` or `REPLY` waits on a
//! server (see `ipc_link`); the wait is inverted while
//!
//! 1. the server is Ready below the client's priority, and
//! 2. a third thread, the medium, runs on the CPU the server last ran on
//!    with `server priority < medium priority < client priority`.
//!
//! The trace has no runmask. A Ready thread that a free or lower CPU did not
//! pick up cannot run there, so its last CPU stands in for where it may run;
//! all CPUs it ever ran on would count the one it started on before pinning.
//! Pieces are judged as in the mutex rule: every open run is cut at each
//! thread state event and judged against the state that held during it.
//! A server seen at or above its blocked client's priority after waiting
//! below it is a boost: inheritance at work.

use crate::inversion::ThreadPrio;
use crate::ipc_link::{Link, MsgLinks};
use crate::timeline::{ThreadKey, Transition};
use ichnos_kev::{KernelCall, ThreadState};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpcInversion {
    /// The client at its priority when it blocked.
    pub client: ThreadPrio,
    /// The server at its priority in the first inverted piece.
    pub server: ThreadPrio,
    /// The in-between thread that ran longest during the wait.
    pub medium: ThreadPrio,
    /// The server's channel and the client's connection, when the trace says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coid: Option<u32>,
    pub start_ns: u64,
    pub duration_ns: u64,
    /// The CPU the named medium ran on.
    pub cpu: u8,
    /// Run time of all medium threads in the wait.
    pub medium_ns: u64,
}

/// A server raised to (at least) its blocked client's priority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpcBoost {
    /// The server at its raised priority.
    pub server: ThreadPrio,
    /// Its priority while it waited in `RECEIVE`.
    pub from_priority: u32,
    pub client: ThreadPrio,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chid: Option<u32>,
    pub time_ns: u64,
}

/// What the finder found, plus, per client pid, how many message waits had
/// a server that waited below its client: the waits inheritance decides.
#[derive(Debug, Default)]
pub struct IpcFindings {
    pub inversions: Vec<IpcInversion>,
    pub boosts: Vec<IpcBoost>,
    pub waits: HashMap<u32, u64>,
}

#[derive(Debug, Clone, Copy)]
struct Segment {
    key: ThreadKey,
    priority: Option<u32>,
    start_ns: u64,
}

/// One message wait as judged so far.
#[derive(Debug)]
struct Judged {
    client: ThreadPrio,
    client_now: u32,
    server_first: Option<u32>,
    span: Option<(u64, u64)>,
    /// Medium run time, priority and first CPU.
    mediums: BTreeMap<ThreadKey, (u64, u32, u8)>,
    boosted: bool,
}

#[derive(Debug, Default)]
pub struct IpcFinder {
    min_duration_ns: u64,
    links: MsgLinks,
    // shortcut: per-CPU run slicing kept here; move onto a shared module
    segments: Vec<Option<Segment>>,
    last_cpu: HashMap<ThreadKey, u8>,
    threads: HashMap<ThreadKey, (ThreadState, Option<u32>)>,
    judged: HashMap<ThreadKey, Judged>,
    out: IpcFindings,
}

impl IpcFinder {
    pub fn new(min_duration_ns: u64) -> Self {
        Self {
            min_duration_ns,
            ..Self::default()
        }
    }

    /// Notes a message call made by `caller`, the thread running on `cpu`.
    pub fn on_kernel_call(
        &mut self,
        cpu: u8,
        time_ns: u64,
        call: &KernelCall,
        caller: Option<ThreadKey>,
    ) {
        if let Some(caller) = caller {
            self.links.on_kernel_call(cpu, call, caller);
            self.note_boosts(time_ns);
        }
    }

    pub fn on_transition(&mut self, t: &Transition) {
        self.credit(t.time_ns);
        for seg in &mut self.segments {
            if seg.is_some_and(|s| s.key == t.key) {
                *seg = None;
            }
        }
        if t.to == ThreadState::Running {
            let cpu = usize::from(t.cpu);
            if self.segments.len() <= cpu {
                self.segments.resize(cpu + 1, None);
            }
            self.segments[cpu] = Some(Segment {
                key: t.key,
                priority: t.priority,
                start_ns: t.time_ns,
            });
            self.last_cpu.insert(t.key, t.cpu);
        }
        self.threads.insert(t.key, (t.to, t.priority));
        if let Some((client, link)) = self.links.on_transition(t) {
            self.close(client, link);
        }
        let blocked = self.links.link(t.key).is_some();
        match (self.judged.get_mut(&t.key), t.priority) {
            (Some(j), _) => j.client_now = t.priority.unwrap_or(j.client_now),
            (None, Some(priority)) if blocked => {
                let client = ThreadPrio {
                    pid: t.key.pid,
                    tid: t.key.tid,
                    priority,
                };
                let judged = Judged {
                    client,
                    client_now: priority,
                    server_first: None,
                    span: None,
                    mediums: BTreeMap::new(),
                    boosted: false,
                };
                self.judged.insert(t.key, judged);
            }
            _ => {}
        }
        self.note_boosts(t.time_ns);
    }

    /// Closes the waits still open at the end of the trace.
    pub fn finish(mut self, end_ns: u64) -> IpcFindings {
        self.credit(end_ns);
        for (client, link) in self.links.drain() {
            self.close(client, link);
        }
        let out = &mut self.out;
        out.inversions
            .sort_by_key(|i| (i.start_ns, i.client.pid, i.client.tid));
        out.boosts
            .sort_by_key(|b| (b.time_ns, b.client.pid, b.client.tid));
        self.out
    }

    fn close(&mut self, client: ThreadKey, link: Link) {
        let (Some(j), Some(server)) = (self.judged.remove(&client), link.server) else {
            return;
        };
        if link.server_from.is_some_and(|p| p < j.client.priority) {
            *self.out.waits.entry(client.pid).or_default() += 1;
        }
        let longest = j.mediums.iter().max_by_key(|(k, m)| (m.0, **k));
        let (Some((key, &(_, priority, cpu))), Some((first_ns, last_ns)), Some(server_priority)) =
            (longest, j.span, j.server_first)
        else {
            return;
        };
        if last_ns - first_ns < self.min_duration_ns {
            return;
        }
        let at = |k: &ThreadKey, priority: u32| ThreadPrio {
            pid: k.pid,
            tid: k.tid,
            priority,
        };
        self.out.inversions.push(IpcInversion {
            client: j.client,
            server: at(&server, server_priority),
            medium: at(key, priority),
            chid: link.chid,
            coid: link.coid,
            start_ns: first_ns,
            duration_ns: last_ns - first_ns,
            cpu,
            medium_ns: j.mediums.values().map(|m| m.0).sum(),
        });
    }

    /// Records a boost the first time a wait's server, having waited below
    /// the client, shows the client's priority or more.
    fn note_boosts(&mut self, time_ns: u64) {
        for (client, j) in self.judged.iter_mut().filter(|(_, j)| !j.boosted) {
            let Some(link) = self.links.link(*client) else {
                continue;
            };
            let (Some(server), Some(from)) = (link.server, link.server_from) else {
                continue;
            };
            let now = self.threads.get(&server).and_then(|s| s.1);
            let Some(now) = now.filter(|&p| from < j.client_now && p >= j.client_now) else {
                continue;
            };
            j.boosted = true;
            self.out.boosts.push(IpcBoost {
                server: ThreadPrio {
                    pid: server.pid,
                    tid: server.tid,
                    priority: now,
                },
                from_priority: from,
                client: j.client,
                chid: link.chid,
                time_ns,
            });
        }
    }

    /// Credits every run's unjudged part up to `now_ns` to the waits it
    /// inverts, then restarts it at `now_ns`.
    fn credit(&mut self, now_ns: u64) {
        for (cpu, seg) in self.segments.iter_mut().enumerate() {
            let Some(seg) = seg.as_mut() else { continue };
            let start_ns = seg.start_ns;
            // a timestamp going back must not reopen time already judged
            seg.start_ns = start_ns.max(now_ns);
            let Some(priority) = seg.priority.filter(|_| now_ns > start_ns) else {
                continue;
            };
            for (client, j) in &mut self.judged {
                let Some(server) = self.links.link(*client).and_then(|l| l.server) else {
                    continue;
                };
                let Some(&(ThreadState::Ready, Some(server_now))) = self.threads.get(&server)
                else {
                    continue;
                };
                if seg.key == *client
                    || seg.key == server
                    || self.last_cpu.get(&server) != Some(&(cpu as u8))
                    || !(server_now < priority && priority < j.client_now)
                {
                    continue;
                }
                j.server_first.get_or_insert(server_now);
                let span = j.span.get_or_insert((start_ns, now_ns));
                *span = (span.0.min(start_ns), span.1.max(now_ns));
                let m = j.mediums.entry(seg.key).or_insert((0, priority, cpu as u8));
                m.0 += now_ns - start_ns;
            }
        }
    }
}

#[cfg(test)]
#[path = "ipc_tests.rs"]
mod tests;
