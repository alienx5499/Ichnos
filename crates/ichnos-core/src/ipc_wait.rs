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

//! One message wait as the message-passing finder judges it.

use crate::inversion::ThreadPrio;
use crate::runs::{is_medium, Slice};
use crate::timeline::ThreadKey;
use std::collections::BTreeMap;

#[derive(Debug)]
pub(crate) struct Judged {
    pub client: ThreadPrio,
    pub client_now: u32,
    pub server_first: Option<u32>,
    pub span: Option<(u64, u64)>,
    /// Medium run time, priority and first CPU.
    pub mediums: BTreeMap<ThreadKey, (u64, u32, u8)>,
    pub boosted: bool,
    /// The server's priority the first time it ran during the wait.
    pub first_run: Option<u32>,
    /// The server ran below the client during the wait.
    pub ran_low: bool,
}

impl Judged {
    pub fn new(client: ThreadPrio) -> Self {
        Self {
            client,
            client_now: client.priority,
            server_first: None,
            span: None,
            mediums: BTreeMap::new(),
            boosted: false,
            first_run: None,
            ran_low: false,
        }
    }

    /// Credits slice `p` to `client`'s wait on `server` if it inverts it.
    pub fn credit(&mut self, client: ThreadKey, server: ThreadKey, server_now: u32, p: &Slice) {
        if p.key == client || p.key == server || !is_medium(server_now, p.priority, self.client_now)
        {
            return;
        }
        self.server_first.get_or_insert(server_now);
        let span = self.span.get_or_insert((p.start_ns, p.end_ns));
        *span = (span.0.min(p.start_ns), span.1.max(p.end_ns));
        let m = self.mediums.entry(p.key).or_insert((0, p.priority, p.cpu));
        m.0 += p.end_ns - p.start_ns;
    }
}
