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

//! Candidate runs against a baseline: one check per metric, plus the
//! inversion checks, each with the facts that decided it.

use crate::inversion::Inversion;
use crate::metrics::{Baseline, Spread, Unit, METRICS};
use crate::summary::Summary;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateOptions {
    /// Allowed growth of a metric's median over the baseline median.
    pub max_regress: f64,
    pub fail_on_inversion: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Pass,
    Fail,
    Skip,
}

/// What a check saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Detail {
    NotInBaseline,
    NotInCandidate,
    Compared {
        unit: Unit,
        candidate: Spread,
        baseline_median: u64,
        limit: u64,
    },
    Inversions {
        runs: usize,
        runs_with: usize,
        worst: Option<Inversion>,
    },
    Waits {
        runs: usize,
        runs_with: usize,
        unresolved: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: &'static str,
    pub status: Status,
    pub detail: Detail,
}

impl Check {
    pub fn failed(&self) -> bool {
        self.status == Status::Fail
    }
}

/// The median of the candidate runs must stay within `max_regress` of the
/// baseline median; medians keep one noisy QEMU run from deciding.
pub fn gate(base: &Baseline, runs: &[Summary], options: &GateOptions) -> Vec<Check> {
    let mut out = Vec::new();
    if options.fail_on_inversion {
        out.push(no_inversions(
            &runs
                .iter()
                .map(|s| s.inversions.as_slice())
                .collect::<Vec<_>>(),
        ));
        out.push(waits_resolved(
            &runs
                .iter()
                .map(|s| s.unresolved_mutex_waits)
                .collect::<Vec<_>>(),
        ));
    }
    for metric in METRICS {
        let cand = Spread::of(runs.iter().map(metric.of));
        let (status, detail) = compare(
            base.metrics.get(metric.name),
            cand,
            metric.unit,
            options.max_regress,
        );
        out.push(Check {
            name: metric.name,
            status,
            detail,
        });
    }
    out
}

fn compare(
    base: Option<&Spread>,
    cand: Option<Spread>,
    unit: Unit,
    max_regress: f64,
) -> (Status, Detail) {
    match (base, cand) {
        (None, _) => (Status::Skip, Detail::NotInBaseline),
        (_, None) => (Status::Skip, Detail::NotInCandidate),
        (Some(b), Some(c)) => {
            let limit = (b.median as f64 * (1.0 + max_regress)).floor() as u64;
            let status = if c.median > limit {
                Status::Fail
            } else {
                Status::Pass
            };
            let detail = Detail::Compared {
                unit,
                candidate: c,
                baseline_median: b.median,
                limit,
            };
            (status, detail)
        }
    }
}

/// `runs` holds each run's inversions.
fn no_inversions(runs: &[&[Inversion]]) -> Check {
    let worst = runs
        .iter()
        .flat_map(|r| r.iter())
        .max_by_key(|i| i.duration_ns);
    Check {
        name: "no_inversions",
        status: if worst.is_some() {
            Status::Fail
        } else {
            Status::Pass
        },
        detail: Detail::Inversions {
            runs: runs.len(),
            runs_with: runs.iter().filter(|r| !r.is_empty()).count(),
            worst: worst.cloned(),
        },
    }
}

/// A mutex wait ichnos could not judge may hide an inversion, so
/// "no inversion" only holds when every wait was resolved.
fn waits_resolved(unresolved: &[u64]) -> Check {
    let total: u64 = unresolved.iter().sum();
    Check {
        name: "waits_resolved",
        status: if total == 0 {
            Status::Pass
        } else {
            Status::Fail
        },
        detail: Detail::Waits {
            runs: unresolved.len(),
            runs_with: unresolved.iter().filter(|&&n| n > 0).count(),
            unresolved: total,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inversion::ThreadPrio;

    const SPREAD: Spread = Spread {
        median: 100,
        worst: 150,
    };

    fn with_median(median: u64) -> Option<Spread> {
        Some(Spread { median, worst: 999 })
    }

    #[test]
    fn median_at_the_limit_passes_above_fails() {
        let (status, detail) = compare(Some(&SPREAD), with_median(120), Unit::Nanos, 0.2);
        assert_eq!(status, Status::Pass);
        assert_eq!(
            detail,
            Detail::Compared {
                unit: Unit::Nanos,
                candidate: with_median(120).unwrap(),
                baseline_median: 100,
                limit: 120,
            }
        );
        let (status, _) = compare(Some(&SPREAD), with_median(121), Unit::Nanos, 0.2);
        assert_eq!(status, Status::Fail);
        let (status, _) = compare(Some(&SPREAD), with_median(101), Unit::Count, 0.0);
        assert_eq!(status, Status::Fail);
    }

    #[test]
    fn missing_metrics_are_skipped() {
        let skip = |b, c| compare(b, c, Unit::Count, 0.2);
        assert_eq!(skip(None, None), (Status::Skip, Detail::NotInBaseline));
        assert_eq!(
            skip(None, with_median(1)),
            (Status::Skip, Detail::NotInBaseline)
        );
        assert_eq!(
            skip(Some(&SPREAD), None),
            (Status::Skip, Detail::NotInCandidate)
        );
    }

    #[test]
    fn worst_inversion_fails_the_gate() {
        let prio = |tid, priority| ThreadPrio {
            pid: 1,
            tid,
            priority,
        };
        let inv = |duration_ns| Inversion {
            sync_p: 0x10,
            owner: prio(2, 10),
            via: None,
            waiter: prio(3, 20),
            medium: prio(4, 15),
            start_ns: 0,
            duration_ns,
            cpu: 0,
            medium_ns: duration_ns,
        };
        let clean = no_inversions(&[&[], &[]]);
        assert_eq!(clean.status, Status::Pass);
        assert_eq!(
            clean.detail,
            Detail::Inversions {
                runs: 2,
                runs_with: 0,
                worst: None
            }
        );
        let c = no_inversions(&[&[inv(5), inv(9)], &[], &[inv(7)]]);
        assert!(c.failed());
        assert_eq!(
            c.detail,
            Detail::Inversions {
                runs: 3,
                runs_with: 2,
                worst: Some(inv(9))
            }
        );
    }

    #[test]
    fn unjudged_waits_fail_the_gate() {
        assert_eq!(waits_resolved(&[0, 0]).status, Status::Pass);
        let c = waits_resolved(&[0, 2, 1]);
        assert!(c.failed());
        assert_eq!(
            c.detail,
            Detail::Waits {
                runs: 3,
                runs_with: 2,
                unresolved: 3
            }
        );
    }
}
