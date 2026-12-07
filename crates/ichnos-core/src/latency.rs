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

//! Latency from the workload's `TraceEvent()` markers, as its
//! [`MarkerSchema`] names them, plus each thread's wakeup latency (see
//! `wakeup`).

use crate::markers::{Marker, MarkerSchema};
use crate::timeline::{ThreadKey, Transition};
use wakeup::Wakeup;

#[path = "wakeup.rs"]
mod wakeup;
use crate::fast_map::FastMap;
use hdrhistogram::Histogram;
use ichnos_kev::UserData;
use serde::{Deserialize, Serialize};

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

pub(crate) fn histogram(significant_digits: u8) -> Histogram<u64> {
    Histogram::new(significant_digits).expect("1 to 5 significant digits are valid")
}

/// Histograms grow to fit; past what memory allows they clamp to their top.
pub(crate) fn record(h: &mut Histogram<u64>, value: u64) {
    if h.record(value).is_err() {
        h.saturating_record(value);
    }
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
    lock_requested: FastMap<u32, u64>,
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
            lock_requested: FastMap::default(),
        }
    }
}

#[derive(Debug, Default)]
pub struct Latency {
    schema: MarkerSchema,
    markers: FastMap<u32, Markers>,
    wakeup: Wakeup,
}

impl Latency {
    pub fn new(schema: MarkerSchema) -> Self {
        Self {
            schema,
            ..Self::default()
        }
    }

    /// Records a user event written by `writer`, the thread running on its CPU.
    pub fn on_marker(&mut self, writer: ThreadKey, code: u16, data: &UserData, time_ns: u64) {
        let m = self.markers.entry(writer.pid).or_default();
        let Some(marker) = self.schema.marker(code) else {
            return;
        };
        match (marker, data) {
            (Marker::RunStart, UserData::Text(text)) => m.run_start = Some(text.clone()),
            (Marker::RunSummary, UserData::Text(text)) => m.run_summary = Some(text.clone()),
            (Marker::LoopStart, &UserData::Pair(_, wake_us)) => {
                m.loops += 1;
                record(&mut m.wake_latency, u64::from(wake_us) * 1000);
            }
            (Marker::LoopEnd, &UserData::Pair(_, response_us)) => {
                record(&mut m.response, u64::from(response_us) * 1000);
            }
            (Marker::DeadlineMiss, UserData::Pair(..)) => m.deadline_misses += 1,
            (Marker::LockRequest, UserData::Pair(..)) => {
                m.lock_requested.insert(writer.tid, time_ns);
            }
            (Marker::LockAcquired, UserData::Pair(..)) => {
                if let Some(since) = m.lock_requested.remove(&writer.tid) {
                    record(&mut m.lock_wait, time_ns.saturating_sub(since));
                }
            }
            _ => {}
        }
    }

    pub fn on_transition(&mut self, t: &Transition) {
        self.wakeup.on_transition(t);
    }

    pub fn markers(&self, pid: u32) -> Option<&Markers> {
        self.markers.get(&pid)
    }

    pub fn wakeup(&self, key: ThreadKey) -> Option<Stats> {
        self.wakeup.stats(key)
    }
}
