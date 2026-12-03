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

//! Who is Ready below a running thread, for naming a semaphore's likely
//! holder.

use crate::fast_map::FastMap;
use crate::timeline::{ThreadKey, ThreadPrio};
use std::collections::BTreeSet;

/// Ready threads of one process, indexed by both thread and priority so
/// checking for any lower Ready thread is O(1) and iterating below a priority
/// stops at the threshold.
#[derive(Debug, Default)]
pub(super) struct ReadySet {
    by_thread: FastMap<ThreadKey, u32>,
    by_prio: BTreeSet<(u32, ThreadKey)>,
}

impl ReadySet {
    pub(super) fn insert(&mut self, key: ThreadKey, priority: u32) {
        if let Some(old) = self.by_thread.insert(key, priority) {
            if old != priority {
                self.by_prio.remove(&(old, key));
                self.by_prio.insert((priority, key));
            }
        } else {
            self.by_prio.insert((priority, key));
        }
    }

    pub(super) fn remove(&mut self, key: ThreadKey) {
        if let Some(old) = self.by_thread.remove(&key) {
            self.by_prio.remove(&(old, key));
        }
    }

    pub(super) fn min_priority(&self) -> Option<u32> {
        self.by_prio.first().map(|&(p, _)| p)
    }

    pub(super) fn below(&self, priority: u32) -> impl Iterator<Item = (ThreadKey, u32)> + '_ {
        self.by_prio
            .range(..(priority, ThreadKey { pid: 0, tid: 0 }))
            .map(|&(p, k)| (k, p))
    }
}

/// Ready lower threads observed while a medium ran: only a single unique
/// candidate names a `likely_holder`.
#[derive(Debug, Clone, Copy, Default)]
pub(super) enum Holders {
    #[default]
    Empty,
    One(ThreadKey, u32),
    Multiple,
}

impl Holders {
    pub(super) fn observe_below(&mut self, iter: impl Iterator<Item = (ThreadKey, u32)>) {
        if matches!(self, Self::Multiple) {
            return;
        }
        for (key, priority) in iter {
            match *self {
                Self::Empty => *self = Self::One(key, priority),
                Self::One(prev, _) if prev == key => *self = Self::One(key, priority),
                Self::One(_, _) => {
                    *self = Self::Multiple;
                    return;
                }
                Self::Multiple => return,
            }
        }
    }

    /// The Ready threads of `ready` below `priority`.
    pub(super) fn below(ready: &ReadySet, priority: u32) -> Self {
        let mut seen = Self::Empty;
        seen.observe_below(ready.below(priority));
        seen
    }

    /// As if `self` then observed the Ready threads `seen` summarises: the
    /// same as observing them one by one, since a thread is Ready only once.
    pub(super) fn merge(&mut self, seen: Holders) {
        *self = match (*self, seen) {
            (Self::Multiple, _) | (_, Self::Multiple) => Self::Multiple,
            (held, Self::Empty) => held,
            (Self::Empty, one) => one,
            (Self::One(a, _), Self::One(b, p)) if a == b => Self::One(b, p),
            (Self::One(..), Self::One(..)) => Self::Multiple,
        };
    }

    pub(super) fn likely(self) -> Option<ThreadPrio> {
        match self {
            Self::One(k, p) => Some(k.at(p)),
            Self::Empty | Self::Multiple => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(tid: u32) -> ThreadKey {
        ThreadKey { pid: 1, tid }
    }

    /// Every start state, then every set of Ready threads seen at once.
    #[test]
    fn merging_a_summary_matches_observing_one_by_one() {
        let starts = [
            Holders::Empty,
            Holders::One(key(1), 5),
            Holders::One(key(2), 5),
            Holders::Multiple,
        ];
        let seen: [&[(ThreadKey, u32)]; 5] = [
            &[],
            &[(key(1), 7)],
            &[(key(2), 7)],
            &[(key(1), 3), (key(2), 4)],
            &[(key(3), 3), (key(1), 4)],
        ];
        for start in starts {
            for ready in seen {
                let mut one_by_one = start;
                one_by_one.observe_below(ready.iter().copied());
                let mut summary = Holders::Empty;
                summary.observe_below(ready.iter().copied());
                let mut merged = start;
                merged.merge(summary);
                assert_eq!(
                    format!("{merged:?}"),
                    format!("{one_by_one:?}"),
                    "{start:?} {ready:?}"
                );
            }
        }
    }
}
