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

//! Priority inversion: a waiter blocked on a mutex whose owner has a lower
//! priority, while a thread with a priority strictly between them runs on the
//! owner's CPU. Each run of such a thread is a slice; all slices within one
//! wait form one episode, from the first slice's start to the last's end.

use crate::sync::{Block, Change};
use crate::timeline::{ThreadKey, Timeline, Transition};
use ichnos_kev::ThreadState;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// A thread with the priority it had in a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadPrio {
    pub pid: u32,
    pub tid: u32,
    pub priority: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inversion {
    /// Address of the mutex in the owner's process.
    pub sync_p: u64,
    pub owner: ThreadPrio,
    pub waiter: ThreadPrio,
    /// The in-between thread that ran longest during the episode.
    pub medium: ThreadPrio,
    pub start_ns: u64,
    pub duration_ns: u64,
    /// The CPU the medium thread ran on, which the owner needed.
    pub cpu: u8,
}

/// The owner ran at (at least) the waiter's priority while the waiter was
/// blocked: priority inheritance at work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Boost {
    pub sync_p: u64,
    /// The owner at its raised priority.
    pub owner: ThreadPrio,
    pub from_priority: u32,
    pub waiter: ThreadPrio,
    pub time_ns: u64,
}

#[derive(Debug, Clone, Copy)]
struct Segment {
    key: ThreadKey,
    priority: Option<u32>,
    start_ns: u64,
}

#[derive(Debug)]
struct Episode {
    sync_p: u64,
    waiter: ThreadPrio,
    owner: ThreadKey,
    owner_priority: u32,
    fallback_cpu: u8,
    start_ns: u64,
    /// First slice start, last slice end and the slices' CPU.
    span: Option<(u64, u64, u8)>,
    medium_run: BTreeMap<ThreadKey, (u64, u32)>,
    boosted: bool,
}

#[derive(Debug, Default)]
pub struct InversionFinder {
    min_duration_ns: u64,
    segments: Vec<Option<Segment>>,
    episodes: HashMap<ThreadKey, Episode>,
    found: Vec<Inversion>,
    boosts: Vec<Boost>,
}

impl InversionFinder {
    pub fn new(min_duration_ns: u64) -> Self {
        Self {
            min_duration_ns,
            ..Self::default()
        }
    }

    /// Feeds a transition already applied to `timeline` and `change` from
    /// the sync model for the same event.
    pub fn on_transition(&mut self, t: &Transition, change: &Change, timeline: &Timeline) {
        for cpu in 0..self.segments.len() {
            let ends = self.segments[cpu].is_some_and(|s| {
                s.key == t.key || (t.to == ThreadState::Running && cpu == usize::from(t.cpu))
            });
            if ends {
                let seg = self.segments[cpu].take();
                self.credit(seg, cpu as u8, t.time_ns, timeline, None);
            }
        }
        if let Some((block, end_ns)) = change.ended {
            self.finish_episode(block.waiter, end_ns, timeline);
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
        }
        if let Some(block) = change.began {
            self.start_episode(&block);
            // inheritance can raise the owner between the lock call and the block
            if let Some(owner) = block.owner {
                self.note_boost(owner, timeline.priority(owner), t.time_ns);
            }
        }
        self.note_boost(t.key, t.priority, t.time_ns);
    }

    /// Closes the episodes still open at the end of the trace.
    pub fn finish(mut self, end_ns: u64, timeline: &Timeline) -> (Vec<Inversion>, Vec<Boost>) {
        let mut waiters: Vec<ThreadKey> = self.episodes.keys().copied().collect();
        waiters.sort();
        for waiter in waiters {
            self.finish_episode(waiter, end_ns, timeline);
        }
        self.found.sort_by_key(|i| (i.start_ns, i.waiter.tid));
        (self.found, self.boosts)
    }

    fn start_episode(&mut self, block: &Block) {
        let (Some(owner), Some(owner_priority), Some(sync_p), Some(priority)) = (
            block.owner,
            block.owner_priority,
            block.sync_p,
            block.waiter_priority,
        ) else {
            return;
        };
        let waiter = ThreadPrio {
            pid: block.waiter.pid,
            tid: block.waiter.tid,
            priority,
        };
        let episode = Episode {
            sync_p,
            waiter,
            owner,
            owner_priority,
            fallback_cpu: block.cpu,
            start_ns: block.start_ns,
            span: None,
            medium_run: BTreeMap::new(),
            boosted: false,
        };
        self.episodes.insert(block.waiter, episode);
    }

    fn finish_episode(&mut self, waiter: ThreadKey, end_ns: u64, timeline: &Timeline) {
        for cpu in 0..self.segments.len() {
            self.credit(
                self.segments[cpu],
                cpu as u8,
                end_ns,
                timeline,
                Some(waiter),
            );
        }
        let Some(e) = self.episodes.remove(&waiter) else {
            return;
        };
        let Some((first, last, cpu)) = e.span else {
            return;
        };
        let longest = e
            .medium_run
            .iter()
            .max_by_key(|(key, (run, _))| (*run, *key));
        let (Some((key, &(_, priority))), true) = (longest, last - first >= self.min_duration_ns)
        else {
            return;
        };
        self.found.push(Inversion {
            sync_p: e.sync_p,
            owner: ThreadPrio {
                pid: e.owner.pid,
                tid: e.owner.tid,
                priority: e.owner_priority,
            },
            waiter: e.waiter,
            medium: ThreadPrio {
                pid: key.pid,
                tid: key.tid,
                priority,
            },
            start_ns: first,
            duration_ns: last - first,
            cpu,
        });
    }

    /// Credits a run of `seg` on `cpu` up to `end_ns` to every open episode
    /// it inverts (or only `waiter`'s).
    fn credit(
        &mut self,
        seg: Option<Segment>,
        cpu: u8,
        end_ns: u64,
        timeline: &Timeline,
        only: Option<ThreadKey>,
    ) {
        let Some(Segment {
            key,
            priority: Some(medium),
            start_ns,
        }) = seg
        else {
            return;
        };
        for (waiter, e) in &mut self.episodes {
            if only.is_some_and(|w| w != *waiter) || key == *waiter || key == e.owner {
                continue;
            }
            let owner = timeline.thread(e.owner);
            let owner_cpu = owner.and_then(|o| o.cpu).unwrap_or(e.fallback_cpu);
            let owner_priority = owner.and_then(|o| o.priority).unwrap_or(e.owner_priority);
            let start = start_ns.max(e.start_ns);
            let between = owner_priority < medium && medium < e.waiter.priority;
            if cpu != owner_cpu || !between || end_ns <= start {
                continue;
            }
            let (first, last, cpu) = e.span.unwrap_or((start, end_ns, cpu));
            e.span = Some((first.min(start), last.max(end_ns), cpu));
            let run = e.medium_run.entry(key).or_insert((0, medium));
            run.0 += end_ns - start;
        }
    }

    /// Records a boost the first time an episode's owner shows `priority` at
    /// or above its waiter's.
    fn note_boost(&mut self, key: ThreadKey, priority: Option<u32>, time_ns: u64) {
        let Some(priority) = priority else {
            return;
        };
        for e in self.episodes.values_mut() {
            let raised = priority >= e.waiter.priority && e.owner_priority < e.waiter.priority;
            if e.owner == key && raised && !e.boosted {
                e.boosted = true;
                self.boosts.push(Boost {
                    sync_p: e.sync_p,
                    owner: ThreadPrio {
                        pid: key.pid,
                        tid: key.tid,
                        priority,
                    },
                    from_priority: e.owner_priority,
                    waiter: e.waiter,
                    time_ns,
                });
            }
        }
    }
}
