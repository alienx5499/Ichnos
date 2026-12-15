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

//! Each thread's state, priority and policy as the trace goes, plus which
//! thread runs on each CPU. Kernel calls and user events carry no thread id,
//! so they belong to whichever thread runs on their CPU.

use crate::fast_map::FastMap;
use ichnos_kev::{Event, EventKind, ProcessEvent, ThreadEvent, ThreadState};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::{Entry, HashMap};

/// A thread, unique within the trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ThreadKey {
    pub pid: u32,
    pub tid: u32,
}

impl ThreadKey {
    /// This thread with `priority`.
    pub fn at(self, priority: u32) -> ThreadPrio {
        ThreadPrio {
            pid: self.pid,
            tid: self.tid,
            priority,
        }
    }
}

/// A thread with the priority it had in a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadPrio {
    pub pid: u32,
    pub tid: u32,
    pub priority: u32,
}

impl ThreadPrio {
    /// The thread without its priority.
    pub fn key(&self) -> ThreadKey {
        ThreadKey {
            pid: self.pid,
            tid: self.tid,
        }
    }
}

/// What is known about a thread at the current point of the trace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadInfo {
    pub state: ThreadState,
    /// Current priority; `None` until a wide-mode event shows it.
    pub priority: Option<u32>,
    pub policy: Option<u32>,
    /// The CPU it last ran on.
    pub cpu: Option<u8>,
    pub name: Option<String>,
}

impl ThreadInfo {
    /// False once the trace showed the thread dead or destroyed.
    fn is_live(&self) -> bool {
        is_live(self.state)
    }
}

fn is_live(state: ThreadState) -> bool {
    !matches!(state, ThreadState::Dead | ThreadState::Destroy)
}

/// One thread state event, after it was applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transition {
    pub key: ThreadKey,
    pub cpu: u8,
    pub time_ns: u64,
    /// The state before; `None` for a thread seen for the first time.
    pub from: Option<ThreadState>,
    pub to: ThreadState,
    pub priority: Option<u32>,
}

#[derive(Debug, Default, Clone)]
pub struct Timeline {
    threads: FastMap<ThreadKey, ThreadInfo>,
    /// Every thread seen, by pid, in tid order.
    by_pid: FastMap<u32, Vec<ThreadKey>>,
    /// How many live threads each pid has, for the pids with any.
    live: FastMap<u32, u32>,
    /// A live pid for each pid index (the low 12 bits) with one.
    pid_index: FastMap<u32, u32>,
    running: Vec<Option<ThreadKey>>,
    process_names: HashMap<u32, String>,
}

impl Timeline {
    /// Applies a thread or process event; returns the transition for thread
    /// state events and `None` for everything else.
    /// Applying and reporting are one step on purpose: the outcome is valid only for this state.
    pub fn apply(&mut self, event: &Event) -> Option<Transition> {
        match &event.kind {
            EventKind::Thread(t) => Some(self.apply_thread(event, t)),
            EventKind::Process(ProcessEvent::ThreadName { pid, tid, name }) => {
                let key = ThreadKey {
                    pid: *pid,
                    tid: *tid,
                };
                if let Some(info) = self.threads.get_mut(&key) {
                    info.name = Some(name.clone());
                }
                None
            }
            EventKind::Process(ProcessEvent::CreateName { pid, name, .. }) => {
                self.process_names.insert(*pid, name.clone());
                None
            }
            _ => None,
        }
    }

    /// Records `t`'s new state and priority, and moves its thread on or off
    /// the CPUs.
    fn apply_thread(&mut self, event: &Event, t: &ThreadEvent) -> Transition {
        let key = ThreadKey {
            pid: t.pid,
            tid: t.tid,
        };
        let (from, info) = self.thread_entry(key, t.state);
        info.state = t.state;
        if let Some(sched) = t.sched {
            info.priority = Some(sched.priority);
            info.policy = Some(sched.policy);
        }
        let priority = info.priority;
        if t.state == ThreadState::Running {
            info.cpu = Some(event.cpu);
        }
        self.set_running(key, from, t.state, event.cpu);
        if from.is_some_and(is_live) != is_live(t.state) {
            self.count_live(t.pid, is_live(t.state));
        }
        Transition {
            key,
            cpu: event.cpu,
            time_ns: event.time.ns,
            from,
            to: t.state,
            priority,
        }
    }

    /// The thread's state before this event (`None` when first seen) and
    /// its info, created in `state` when first seen.
    fn thread_entry(
        &mut self,
        key: ThreadKey,
        state: ThreadState,
    ) -> (Option<ThreadState>, &mut ThreadInfo) {
        match self.threads.entry(key) {
            Entry::Occupied(e) => (Some(e.get().state), e.into_mut()),
            Entry::Vacant(e) => {
                let tids = self.by_pid.entry(key.pid).or_default();
                let at = tids.partition_point(|k| *k < key);
                tids.insert(at, key);
                (
                    None,
                    e.insert(ThreadInfo {
                        state,
                        priority: None,
                        policy: None,
                        cpu: None,
                        name: None,
                    }),
                )
            }
        }
    }

    /// Clears `key` from every CPU, then puts it on `cpu` when it is Running.
    /// Only a thread that was Running can hold a CPU slot, so the others skip the scan.
    fn set_running(
        &mut self,
        key: ThreadKey,
        from: Option<ThreadState>,
        state: ThreadState,
        cpu: u8,
    ) {
        if from == Some(ThreadState::Running) {
            for slot in self.running.iter_mut().filter(|s| **s == Some(key)) {
                *slot = None;
            }
        }
        if state == ThreadState::Running {
            let cpu = usize::from(cpu);
            if self.running.len() <= cpu {
                self.running.resize(cpu + 1, None);
            }
            self.running[cpu] = Some(key);
        }
    }

    /// Counts a thread of `pid` coming alive or dying, and keeps the pid
    /// index naming a live pid while one has the index.
    fn count_live(&mut self, pid: u32, alive: bool) {
        let index = pid & 0xfff;
        if alive {
            *self.live.entry(pid).or_default() += 1;
            self.pid_index.entry(index).or_insert(pid);
            return;
        }
        let Entry::Occupied(mut count) = self.live.entry(pid) else {
            return;
        };
        *count.get_mut() -= 1;
        if *count.get() > 0 {
            return;
        }
        count.remove();
        if self.pid_index.get(&index) == Some(&pid) {
            // another live pid may share the index; scanned once per process end
            match self.live.keys().find(|p| *p & 0xfff == index) {
                Some(&other) => self.pid_index.insert(index, other),
                None => self.pid_index.remove(&index),
            };
        }
    }

    /// The thread running on `cpu`, if the trace has shown one.
    pub fn running_on(&self, cpu: u8) -> Option<ThreadKey> {
        self.running.get(usize::from(cpu)).copied().flatten()
    }

    pub fn thread(&self, key: ThreadKey) -> Option<&ThreadInfo> {
        self.threads.get(&key)
    }

    pub fn priority(&self, key: ThreadKey) -> Option<u32> {
        self.thread(key).and_then(|t| t.priority)
    }

    pub fn threads(&self) -> impl Iterator<Item = (&ThreadKey, &ThreadInfo)> {
        self.threads.iter()
    }

    /// The threads of `pid` the trace has not yet shown dead or destroyed, in tid order.
    pub fn live_threads(&self, pid: u32) -> Vec<ThreadKey> {
        let tids = self.by_pid.get(&pid).into_iter().flatten();
        tids.filter(|k| self.threads.get(k).is_some_and(ThreadInfo::is_live))
            .copied()
            .collect()
    }

    /// A pid whose low 12 bits are `index` and that has a live thread.
    pub fn live_pid_with_index(&self, index: u32) -> Option<u32> {
        self.pid_index.get(&index).copied()
    }

    pub fn process_name(&self, pid: u32) -> Option<&str> {
        self.process_names.get(&pid).map(String::as_str)
    }

    /// Every process name the trace gave, by pid.
    pub fn process_names(&self) -> impl Iterator<Item = (u32, &str)> {
        self.process_names.iter().map(|(&pid, n)| (pid, n.as_str()))
    }
}

#[cfg(test)]
#[path = "timeline_tests.rs"]
mod tests;
