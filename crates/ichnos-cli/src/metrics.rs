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

//! The gated metrics, their median and worst over several runs, and the
//! baseline file that stores them.

use anyhow::{bail, Context, Result};
use ichnos_core::{Stats, Summary};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const BASELINE_VERSION: u32 = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Count,
    Nanos,
}

pub struct Metric {
    pub name: &'static str,
    pub unit: Unit,
    pub of: fn(&Summary) -> Option<u64>,
}

fn p99(s: &Option<Stats>) -> Option<u64> {
    s.as_ref().map(|s| s.p99_ns)
}

fn max(s: &Option<Stats>) -> Option<u64> {
    s.as_ref().map(|s| s.max_ns)
}

/// Every metric is "lower is better". Marker metrics are absent from traces
/// without the run's `TraceEvent()` markers.
pub const METRICS: &[Metric] = &[
    Metric {
        name: "inversions",
        unit: Unit::Count,
        of: |s| Some(s.inversion_totals.count),
    },
    Metric {
        name: "worst_inversion_ns",
        unit: Unit::Nanos,
        of: |s| Some(s.inversion_totals.worst_ns),
    },
    Metric {
        name: "deadline_misses",
        unit: Unit::Count,
        of: |s| (s.markers.loops > 0).then_some(s.markers.deadline_misses),
    },
    Metric {
        name: "response_p99_ns",
        unit: Unit::Nanos,
        of: |s| p99(&s.markers.response),
    },
    Metric {
        name: "response_max_ns",
        unit: Unit::Nanos,
        of: |s| max(&s.markers.response),
    },
    Metric {
        name: "wake_latency_p99_ns",
        unit: Unit::Nanos,
        of: |s| p99(&s.markers.wake_latency),
    },
    Metric {
        name: "lock_wait_max_ns",
        unit: Unit::Nanos,
        of: |s| max(&s.markers.lock_wait),
    },
    Metric {
        name: "mutex_wait_max_ns",
        unit: Unit::Nanos,
        of: |s| s.waits.mutex.worst.as_ref().map(|w| w.duration_ns),
    },
];

/// One metric over several runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spread {
    pub median: u64,
    pub worst: u64,
}

impl Spread {
    /// `None` when no run has the metric.
    pub fn of(values: impl IntoIterator<Item = Option<u64>>) -> Option<Self> {
        let mut v: Vec<u64> = values.into_iter().flatten().collect();
        v.sort_unstable();
        let n = v.len();
        let median = match n {
            0 => return None,
            _ if n % 2 == 1 => v[n / 2],
            _ => (v[n / 2 - 1] + v[n / 2]) / 2,
        };
        Some(Self {
            median,
            worst: v[n - 1],
        })
    }
}

pub fn spreads(summaries: &[Summary]) -> BTreeMap<String, Spread> {
    METRICS
        .iter()
        .filter_map(|m| {
            let spread = Spread::of(summaries.iter().map(m.of))?;
            Some((m.name.to_string(), spread))
        })
        .collect()
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Baseline {
    pub version: u32,
    pub tool: String,
    pub traces: Vec<String>,
    pub metrics: BTreeMap<String, Spread>,
}

impl Baseline {
    pub fn new(paths: &[PathBuf], summaries: &[Summary]) -> Self {
        Self {
            version: BASELINE_VERSION,
            tool: format!("ichnos {}", env!("CARGO_PKG_VERSION")),
            traces: paths.iter().map(|p| p.display().to_string()).collect(),
            metrics: spreads(summaries),
        }
    }

    pub fn read(path: &Path) -> Result<Self> {
        let shown = path.display();
        let text =
            std::fs::read_to_string(path).with_context(|| format!("{shown}: cannot read"))?;
        let baseline: Self = serde_json::from_str(&text)
            .with_context(|| format!("{shown}: not an ichnos baseline"))?;
        if baseline.version != BASELINE_VERSION {
            bail!(
                "{shown}: baseline version {} is not supported (expected {BASELINE_VERSION})",
                baseline.version
            );
        }
        Ok(baseline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_and_worst() {
        assert_eq!(Spread::of([]), None);
        assert_eq!(Spread::of([None, None]), None);
        let s = |median, worst| Some(Spread { median, worst });
        assert_eq!(Spread::of([Some(5)]), s(5, 5));
        assert_eq!(Spread::of([Some(9), None, Some(1), Some(4)]), s(4, 9));
        assert_eq!(Spread::of([Some(9), Some(1), Some(4), Some(6)]), s(5, 9));
    }
}
