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
//! baseline that stores them.

use crate::latency::Stats;
use crate::summary::Summary;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use thiserror::Error;

/// Bumped when a metric or field is renamed or changes meaning.
pub const BASELINE_VERSION: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
        name: "inversion_max_ns",
        unit: Unit::Nanos,
        of: |s| Some(s.inversion_totals.max_ns),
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
    pub max: u64,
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
            // sorted, so this cannot overflow as `(a + b) / 2` can
            _ => v[n / 2 - 1] + (v[n / 2] - v[n / 2 - 1]) / 2,
        };
        Some(Self {
            median,
            max: v[n - 1],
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Baseline {
    pub version: u32,
    pub tool: String,
    pub traces: Vec<String>,
    pub metrics: BTreeMap<String, Spread>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BaselineError {
    #[error("baseline version {0} is not supported (expected {BASELINE_VERSION})")]
    Version(u32),
}

impl Baseline {
    /// `tool` names the writer; `traces` names the runs in `summaries`.
    pub fn new(tool: String, traces: Vec<String>, summaries: &[Summary]) -> Self {
        Self {
            version: BASELINE_VERSION,
            tool,
            traces,
            metrics: spreads(summaries),
        }
    }

    /// A baseline of `summaries`, read from `paths`, stamped with the
    /// version of the analysis that measured them.
    pub fn from_traces<P: AsRef<Path>>(paths: &[P], summaries: &[Summary]) -> Self {
        Self::new(
            format!("ichnos {}", env!("CARGO_PKG_VERSION")),
            paths
                .iter()
                .map(|p| p.as_ref().display().to_string())
                .collect(),
            summaries,
        )
    }

    /// A parsed baseline, refused when another version wrote it.
    pub fn supported(self) -> Result<Self, BaselineError> {
        match self.version {
            BASELINE_VERSION => Ok(self),
            other => Err(BaselineError::Version(other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_and_max() {
        assert_eq!(Spread::of([]), None);
        assert_eq!(Spread::of([None, None]), None);
        let s = |median, max| Some(Spread { median, max });
        assert_eq!(Spread::of([Some(5)]), s(5, 5));
        assert_eq!(Spread::of([Some(9), None, Some(1), Some(4)]), s(4, 9));
        assert_eq!(Spread::of([Some(9), Some(1), Some(4), Some(6)]), s(5, 9));
    }

    #[test]
    fn median_of_two_huge_values_does_not_overflow() {
        let s = Spread::of([Some(u64::MAX), Some(u64::MAX - 2)]).unwrap();
        assert_eq!((s.median, s.max), (u64::MAX - 1, u64::MAX));
        let s = Spread::of([Some(u64::MAX), Some(u64::MAX)]).unwrap();
        assert_eq!(s.median, u64::MAX);
    }

    #[test]
    fn other_versions_are_refused() {
        let base = Baseline::new("ichnos 0.1.0".into(), vec![], &[]);
        assert_eq!(base.clone().supported(), Ok(base.clone()));
        let old = Baseline { version: 1, ..base };
        assert_eq!(
            old.supported().unwrap_err().to_string(),
            "baseline version 1 is not supported (expected 2)"
        );
    }
}
