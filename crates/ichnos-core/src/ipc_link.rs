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

//! Which server holds each blocked client's message.
//!
//! - A client blocks in `REPLY` when a thread was receiving: the kernel hands
//!   the message over inside the client's `MSG_SENDV`, so the server is the
//!   thread that leaves `RECEIVE` on that CPU during the call.
//! - It blocks in `SEND` when no thread was receiving; its likely server is
//!   the thread last seen receiving on the channel this connection reached
//!   before.
//! - A `MSG_RECEIVEV` exit that names the client (servers that pass an info
//!   buffer) wins over both.

use crate::fast_map::FastMap;
use crate::timeline::{ThreadKey, Transition};
use ichnos_kev::{KernelCall, MsgCall, ThreadState};

/// procnto runs every call at its caller's priority, and its calls are
/// system calls in message form, not the run's own servers.
const PROCNTO_PID: u32 = 1;

/// A client blocked in `SEND` or `REPLY`, and its server as far as known.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Link {
    pub(crate) coid: Option<u32>,
    pub(crate) chid: Option<u32>,
    pub(crate) server: Option<ThreadKey>,
    /// The server's priority while it waited in `RECEIVE`, else when named.
    pub(crate) server_from: Option<u32>,
}

/// A send call on one CPU, until another thread's event ends it there.
#[derive(Debug, Clone, Copy)]
struct PendingSend {
    client: ThreadKey,
    coid: u32,
    server: Option<ThreadKey>,
}

#[derive(Debug, Default)]
pub(crate) struct MsgLinks {
    sends: FastMap<u8, PendingSend>,
    receives: FastMap<u8, (ThreadKey, u32)>,
    /// Each thread's last receive: the channel and its priority meanwhile.
    receiving: FastMap<ThreadKey, (u32, Option<u32>)>,
    /// The thread last seen receiving on each channel, by server pid and chid.
    receivers: FastMap<(u32, u32), ThreadKey>,
    /// Where each connection led, by client pid and coid: server pid, chid.
    connections: FastMap<(u32, u32), (u32, u32)>,
    priorities: FastMap<ThreadKey, u32>,
    links: FastMap<ThreadKey, Link>,
    /// The clients of the open waits that name each thread as their server.
    servers: FastMap<ThreadKey, Vec<ThreadKey>>,
}

impl MsgLinks {
    /// Notes a message call made by `caller`, the thread running on `cpu`.
    pub(crate) fn on_kernel_call(&mut self, cpu: u8, call: &KernelCall, caller: ThreadKey) {
        match call.msg_call() {
            Some(MsgCall::Send { coid }) => {
                let send = PendingSend {
                    client: caller,
                    coid,
                    server: None,
                };
                self.sends.insert(cpu, send);
            }
            Some(MsgCall::Receive { chid }) => {
                self.receives.insert(cpu, (caller, chid));
            }
            Some(MsgCall::Received {
                pid,
                tid,
                chid,
                coid,
                ..
            }) => {
                let client = ThreadKey { pid, tid };
                if let Some(link) = self.links.get_mut(&client) {
                    (link.chid, link.coid) = (Some(chid), Some(coid));
                }
                self.assign(client, caller);
            }
            None => {}
        }
    }

    /// Applies a state change; returns the wait it ended, if any.
    pub(crate) fn on_transition(&mut self, t: &Transition) -> Option<(ThreadKey, Link)> {
        if let Some(p) = t.priority {
            self.priorities.insert(t.key, p);
        }
        if t.to == ThreadState::Receive {
            if let Some((_, chid)) = self.receives.remove(&t.cpu).filter(|r| r.0 == t.key) {
                self.receiving.insert(t.key, (chid, t.priority));
                self.receivers.insert((t.key.pid, chid), t.key);
            }
        }
        if let Some(send) = self.sends.get_mut(&t.cpu).filter(|s| s.client != t.key) {
            let picked = t.from == Some(ThreadState::Receive)
                && matches!(t.to, ThreadState::Ready | ThreadState::Running);
            if picked && send.server.is_none() {
                send.server = Some(t.key);
                let client = send.client;
                self.assign(client, t.key);
            } else {
                self.sends.remove(&t.cpu);
            }
        }
        let blocked = matches!(t.to, ThreadState::Send | ThreadState::Reply);
        match (self.links.contains_key(&t.key), blocked) {
            (false, true) => self.open(t),
            (true, false) => return self.close(t.key),
            _ => {}
        }
        None
    }

    pub(crate) fn link(&self, client: ThreadKey) -> Option<&Link> {
        self.links.get(&client)
    }

    /// Whether `key` is the server of an open wait.
    pub(crate) fn serves(&self, key: ThreadKey) -> bool {
        self.servers.contains_key(&key)
    }

    /// Each server of an open wait with the clients waiting on it.
    pub(crate) fn servers(&self) -> impl Iterator<Item = (ThreadKey, &[ThreadKey])> {
        self.servers.iter().map(|(s, c)| (*s, c.as_slice()))
    }

    /// The clients of the open waits `server` serves.
    pub(crate) fn clients_of(&self, server: ThreadKey) -> &[ThreadKey] {
        self.servers.get(&server).map_or(&[], Vec::as_slice)
    }

    /// Ends every open wait, by client.
    pub(crate) fn drain(&mut self) -> Vec<(ThreadKey, Link)> {
        self.servers.clear();
        let mut open: Vec<(ThreadKey, Link)> = self.links.drain().collect();
        open.sort_by_key(|(client, _)| *client);
        open
    }

    fn open(&mut self, t: &Transition) {
        let send = self
            .sends
            .get(&t.cpu)
            .copied()
            .filter(|s| s.client == t.key);
        let link = Link {
            coid: send.map(|s| s.coid),
            ..Link::default()
        };
        self.links.insert(t.key, link);
        let led = send.and_then(|s| self.connections.get(&(t.key.pid, s.coid)));
        let likely = led.and_then(|at| self.receivers.get(at).copied());
        if let Some(server) = send.and_then(|s| s.server).or(likely) {
            self.assign(t.key, server);
        }
    }

    fn close(&mut self, client: ThreadKey) -> Option<(ThreadKey, Link)> {
        self.sends.retain(|_, s| s.client != client);
        let link = self.links.remove(&client)?;
        unserve(&mut self.servers, link.server, client);
        Some((client, link))
    }

    /// Names `server` as the thread holding `client`'s message.
    fn assign(&mut self, client: ThreadKey, server: ThreadKey) {
        let Some(link) = self.links.get_mut(&client) else {
            return;
        };
        if link.server == Some(server) || server == client || server.pid == PROCNTO_PID {
            return;
        }
        let (chid, from) = self.receiving.get(&server).copied().unzip();
        unserve(&mut self.servers, link.server, client);
        self.servers.entry(server).or_default().push(client);
        link.server = Some(server);
        link.chid = link.chid.or(chid);
        link.server_from = from
            .flatten()
            .or_else(|| self.priorities.get(&server).copied());
        if let (Some(coid), Some(chid)) = (link.coid, link.chid) {
            (self.connections).insert((client.pid, coid), (server.pid, chid));
        }
    }
}

/// Drops `client`'s wait from `server`'s clients.
fn unserve(
    servers: &mut FastMap<ThreadKey, Vec<ThreadKey>>,
    server: Option<ThreadKey>,
    client: ThreadKey,
) {
    let Some(server) = server else { return };
    if let Some(clients) = servers.get_mut(&server) {
        clients.retain(|c| *c != client);
        if clients.is_empty() {
            servers.remove(&server);
        }
    }
}
