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

//! Wake-up latency of any thread: the time from becoming ready after a
//! block to running.

use super::{histogram, record, stats, Stats};
use crate::timeline::{ThreadKey, Transition};
use hdrhistogram::Histogram;
use ichnos_kev::ThreadState;
use std::collections::HashMap;

#[derive(Debug, Default)]
pub(crate) struct Wakeup {
    /// 2 significant digits keep one histogram per thread small.
    latency: HashMap<ThreadKey, Histogram<u64>>,
    ready_since: HashMap<ThreadKey, u64>,
}

impl Wakeup {
    pub(crate) fn on_transition(&mut self, t: &Transition) {
        match t.to {
            ThreadState::Ready if t.from != Some(ThreadState::Running) => {
                self.ready_since.entry(t.key).or_insert(t.time_ns);
            }
            ThreadState::Ready => {}
            ThreadState::Running => {
                if let Some(since) = self.ready_since.remove(&t.key) {
                    let h = self.latency.entry(t.key).or_insert_with(|| histogram(2));
                    record(h, t.time_ns.saturating_sub(since));
                }
            }
            _ => {
                self.ready_since.remove(&t.key);
            }
        }
    }

    pub(crate) fn stats(&self, key: ThreadKey) -> Option<Stats> {
        self.latency.get(&key).and_then(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(time_ns: u64, from: Option<ThreadState>, to: ThreadState) -> Transition {
        Transition {
            key: ThreadKey { pid: 1, tid: 2 },
            cpu: 0,
            time_ns,
            from,
            to,
            priority: None,
        }
    }

    #[test]
    fn measures_ready_after_a_block_to_running() {
        let mut w = Wakeup::default();
        w.on_transition(&t(0, None, ThreadState::Mutex));
        w.on_transition(&t(100, Some(ThreadState::Mutex), ThreadState::Ready));
        w.on_transition(&t(350, Some(ThreadState::Ready), ThreadState::Running));
        // preempted: Running to Ready is not a wake-up
        w.on_transition(&t(400, Some(ThreadState::Running), ThreadState::Ready));
        w.on_transition(&t(900, Some(ThreadState::Ready), ThreadState::Running));
        let s = w.stats(ThreadKey { pid: 1, tid: 2 }).unwrap();
        assert_eq!((s.count, s.min_ns, s.max_ns), (1, 250, 250));
        assert_eq!(w.stats(ThreadKey { pid: 1, tid: 3 }), None);
    }
}
