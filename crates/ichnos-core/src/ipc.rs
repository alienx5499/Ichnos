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
//! Slices are judged as in the mutex rule: every open run is cut at each
//! thread state event and judged against the state that held during it.
//! A server seen at or above its blocked client's priority after waiting
//! below it is a boost: inheritance at work.

use crate::fast_map::FastMap;
use crate::inversion::ThreadPrio;
use crate::ipc_link::{Link, MsgLinks};
use crate::runs::{is_medium, OpenRuns, Slice};
use crate::timeline::{ThreadKey, Transition};
use ichnos_kev::{KernelCall, MsgCall, ThreadState};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpcInversion {
    /// The client at its priority when it blocked.
    pub client: ThreadPrio,
    /// The server at its priority in the first inverted slice.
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
    pub waits: FastMap<u32, u64>,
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
    runs: OpenRuns,
    last_cpu: FastMap<ThreadKey, u8>,
    threads: FastMap<ThreadKey, (ThreadState, Option<u32>)>,
    judged: FastMap<ThreadKey, Judged>,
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
            // only a receive naming its client changes a link: to this server
            if matches!(call.msg_call(), Some(MsgCall::Received { .. })) {
                self.note_boosts(time_ns, caller);
            }
        }
    }

    pub fn on_transition(&mut self, t: &Transition) {
        self.credit(t.time_ns);
        self.runs.on_transition(t);
        if t.to == ThreadState::Running {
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
        // a boost needs a change to the client or its server: here only `t.key`
        if self.judged.contains_key(&t.key) || self.links.serves(t.key) {
            self.note_boosts(t.time_ns, t.key);
        }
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
    /// the client, shows the client's priority or more. Checks the waits
    /// whose client or server is `changed`, the thread whose event this is.
    fn note_boosts(&mut self, time_ns: u64, changed: ThreadKey) {
        let clients = std::iter::once(&changed).chain(self.links.clients_of(changed));
        for client in clients {
            let Some(j) = self.judged.get_mut(client).filter(|j| !j.boosted) else {
                continue;
            };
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
        let slices = self.runs.cut(now_ns);
        if slices.is_empty() {
            return;
        }
        for (server, clients) in self.links.servers() {
            let Some(&(ThreadState::Ready, Some(server_now))) = self.threads.get(&server) else {
                continue;
            };
            let Some(&server_cpu) = self.last_cpu.get(&server) else {
                continue;
            };
            // only a run on the server's CPU can keep it off; there is at
            // most one per CPU and the slices come by CPU
            let Ok(at) = slices.binary_search_by_key(&server_cpu, |p| p.cpu) else {
                continue;
            };
            let p = &slices[at];
            for client in clients {
                let Some(j) = self.judged.get_mut(client) else {
                    continue;
                };
                credit_wait(j, *client, server, server_now, p);
            }
        }
    }
}

/// Credits slice `p` to `client`'s wait on `server` if it inverts it.
fn credit_wait(j: &mut Judged, client: ThreadKey, server: ThreadKey, server_now: u32, p: &Slice) {
    if p.key == client || p.key == server || !is_medium(server_now, p.priority, j.client_now) {
        return;
    }
    j.server_first.get_or_insert(server_now);
    let span = j.span.get_or_insert((p.start_ns, p.end_ns));
    *span = (span.0.min(p.start_ns), span.1.max(p.end_ns));
    let m = j.mediums.entry(p.key).or_insert((0, p.priority, p.cpu));
    m.0 += p.end_ns - p.start_ns;
}

#[cfg(test)]
#[path = "ipc_tests.rs"]
mod tests;
