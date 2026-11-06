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

//! Latency from the workload's `TraceEvent()` markers (codes in
//! qnx/README.md) and, for any thread, wake-up latency: the time from
//! becoming ready after a block to running.

use crate::timeline::{ThreadKey, Transition};
use hdrhistogram::Histogram;
use ichnos_kev::{ThreadState, UserData};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const RUN_START: u16 = 1;
pub const RUN_SUMMARY: u16 = 2;
const LOOP_START: u16 = 10;
const LOOP_END: u16 = 11;
const DEADLINE_MISS: u16 = 12;
const LOCK_REQUEST: u16 = 20;
const LOCK_ACQUIRED: u16 = 21;

/// Distribution of one latency metric, in nanoseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    pub count: u64,
    pub min_ns: u64,
    pub p50_ns: u64,
    pub p90_ns: u64,
    pub p99_ns: u64,
    pub max_ns: u64,
}

/// `hdrhistogram` reports each value as the highest one equal to it at the
/// histogram's precision.
pub fn stats(h: &Histogram<u64>) -> Option<Stats> {
    (!h.is_empty()).then(|| Stats {
        count: h.len(),
        min_ns: h.min(),
        p50_ns: h.value_at_quantile(0.50),
        p90_ns: h.value_at_quantile(0.90),
        p99_ns: h.value_at_quantile(0.99),
        max_ns: h.max(),
    })
}

fn histogram(significant_digits: u8) -> Histogram<u64> {
    Histogram::new(significant_digits).expect("1 to 5 significant digits are valid")
}

/// One process's markers.
#[derive(Debug)]
pub struct Markers {
    pub run_start: Option<String>,
    pub run_summary: Option<String>,
    pub loops: u64,
    pub deadline_misses: u64,
    pub wake_latency: Histogram<u64>,
    pub response: Histogram<u64>,
    pub lock_wait: Histogram<u64>,
    lock_requested: HashMap<u32, u64>,
}

impl Default for Markers {
    fn default() -> Self {
        Self {
            run_start: None,
            run_summary: None,
            loops: 0,
            deadline_misses: 0,
            wake_latency: histogram(3),
            response: histogram(3),
            lock_wait: histogram(3),
            lock_requested: HashMap::new(),
        }
    }
}

#[derive(Debug, Default)]
pub struct Latency {
    markers: HashMap<u32, Markers>,
    /// Wake-up histograms; 2 digits keep one per thread small.
    wakeup: HashMap<ThreadKey, Histogram<u64>>,
    ready_since: HashMap<ThreadKey, u64>,
}

impl Latency {
    /// Records a user event written by `writer`, the thread running on its CPU.
    pub fn on_marker(&mut self, writer: ThreadKey, code: u16, data: &UserData, time_ns: u64) {
        let m = self.markers.entry(writer.pid).or_default();
        match (code, data) {
            (RUN_START, UserData::Text(text)) => m.run_start = Some(text.clone()),
            (RUN_SUMMARY, UserData::Text(text)) => m.run_summary = Some(text.clone()),
            (LOOP_START, &UserData::Pair(_, wake_us)) => {
                m.loops += 1;
                record(&mut m.wake_latency, u64::from(wake_us) * 1000);
            }
            (LOOP_END, &UserData::Pair(_, response_us)) => {
                record(&mut m.response, u64::from(response_us) * 1000);
            }
            (DEADLINE_MISS, UserData::Pair(..)) => m.deadline_misses += 1,
            (LOCK_REQUEST, UserData::Pair(..)) => {
                m.lock_requested.insert(writer.tid, time_ns);
            }
            (LOCK_ACQUIRED, UserData::Pair(..)) => {
                if let Some(since) = m.lock_requested.remove(&writer.tid) {
                    record(&mut m.lock_wait, time_ns.saturating_sub(since));
                }
            }
            _ => {}
        }
    }

    pub fn on_transition(&mut self, t: &Transition) {
        match t.to {
            ThreadState::Ready if t.from != Some(ThreadState::Running) => {
                self.ready_since.entry(t.key).or_insert(t.time_ns);
            }
            ThreadState::Ready => {}
            ThreadState::Running => {
                if let Some(since) = self.ready_since.remove(&t.key) {
                    let h = self.wakeup.entry(t.key).or_insert_with(|| histogram(2));
                    record(h, t.time_ns.saturating_sub(since));
                }
            }
            _ => {
                self.ready_since.remove(&t.key);
            }
        }
    }

    pub fn markers(&self, pid: u32) -> Option<&Markers> {
        self.markers.get(&pid)
    }

    pub fn wakeup(&self, key: ThreadKey) -> Option<Stats> {
        self.wakeup.get(&key).and_then(stats)
    }
}

/// Histograms grow to fit; past what memory allows they clamp to their top.
fn record(h: &mut Histogram<u64>, value: u64) {
    if h.record(value).is_err() {
        h.saturating_record(value);
    }
}
