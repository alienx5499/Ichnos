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
use crate::ipc::IpcInversion;
use crate::metrics::{Baseline, Spread, Unit, METRICS};
use crate::sem::SemStall;
use crate::summary::Summary;

/// Names of the inversion checks; metric checks are named after their metric.
pub const NO_INVERSIONS: &str = "no_inversions";
pub const WAITS_RESOLVED: &str = "waits_resolved";
pub const NO_SEM_STALLS: &str = "no_sem_stalls";
pub const NO_IPC_INVERSIONS: &str = "no_ipc_inversions";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateOptions {
    /// Allowed growth of a metric's median over the baseline median.
    pub max_regress: f64,
    pub fail_on_inversion: bool,
}

/// The `ichnos gate` defaults: 20% growth allowed, inversions not checked.
impl Default for GateOptions {
    fn default() -> Self {
        Self {
            max_regress: 0.20,
            fail_on_inversion: false,
        }
    }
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
    SemStalls {
        runs: usize,
        runs_with: usize,
        worst: Option<SemStall>,
    },
    IpcInversions {
        runs: usize,
        runs_with: usize,
        worst: Option<IpcInversion>,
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

/// The overall result of a gate: it passes when no check failed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Verdict {
    pub failed: usize,
    pub total: usize,
}

impl Verdict {
    pub fn of(statuses: impl IntoIterator<Item = Status>) -> Self {
        statuses.into_iter().fold(Self::default(), |v, s| Self {
            failed: v.failed + usize::from(s == Status::Fail),
            total: v.total + 1,
        })
    }

    pub fn passed(&self) -> bool {
        self.failed == 0
    }
}

/// The `ichnos gate` checks: the inversion checks when
/// `options.fail_on_inversion` is set, then one check per metric.
pub fn gate(base: &Baseline, runs: &[Summary], options: &GateOptions) -> Vec<Check> {
    let mut out = Vec::new();
    if options.fail_on_inversion {
        out.extend(inversion_checks(runs));
    }
    out.extend(metric_checks(base, runs, options.max_regress));
    out
}

/// The inversion checks; they need no baseline.
pub fn inversion_checks(runs: &[Summary]) -> Vec<Check> {
    let unresolved: Vec<_> = runs.iter().map(|s| s.unresolved_mutex_waits).collect();
    let mut out = vec![
        no_inversions(&per_run(runs, |s| &s.inversions)),
        waits_resolved(&unresolved),
    ];
    // only runs that wait on semaphores at all get this row
    if runs.iter().any(|s| s.waits.semaphore.count > 0) {
        out.push(no_sem_stalls(&per_run(runs, |s| &s.sem_stalls)));
    }
    // only runs with message waits that inheritance decides get this row
    if runs.iter().any(|s| s.ipc_waits > 0) {
        out.push(no_ipc_inversions(&per_run(runs, |s| &s.ipc_inversions)));
    }
    out
}

/// Each run's findings of one kind.
fn per_run<'a, T>(runs: &'a [Summary], findings: fn(&'a Summary) -> &'a Vec<T>) -> Vec<&'a [T]> {
    runs.iter().map(|s| findings(s).as_slice()).collect()
}

/// The median of the candidate runs must stay within `max_regress` of the
/// baseline median; medians keep one noisy QEMU run from deciding.
pub fn metric_checks(base: &Baseline, runs: &[Summary], max_regress: f64) -> Vec<Check> {
    METRICS
        .iter()
        .map(|metric| {
            let cand = Spread::of(runs.iter().map(metric.of));
            let (status, detail) = compare(
                base.metrics.get(metric.name),
                cand,
                metric.unit,
                max_regress,
            );
            Check {
                name: metric.name,
                status,
                detail,
            }
        })
        .collect()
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

/// `Fail` when the check found something, else `Pass`.
fn fail_if(found: bool) -> Status {
    if found {
        Status::Fail
    } else {
        Status::Pass
    }
}

/// How many runs had a finding, and the longest finding of all runs; a tie
/// goes to the later one.
fn worst<T: Clone>(runs: &[&[T]], duration_ns: fn(&T) -> u64) -> (usize, Option<T>) {
    let runs_with = runs.iter().filter(|r| !r.is_empty()).count();
    let worst = runs
        .iter()
        .flat_map(|r| r.iter())
        .max_by_key(|f| duration_ns(f));
    (runs_with, worst.cloned())
}

/// Builds a gate check from per-run findings, failing if any run has one.
fn finding_check<T: Clone>(
    name: &'static str,
    runs: &[&[T]],
    duration_ns: fn(&T) -> u64,
    detail: impl FnOnce(usize, usize, Option<T>) -> Detail,
) -> Check {
    let (runs_with, worst) = worst(runs, duration_ns);
    Check {
        name,
        status: fail_if(worst.is_some()),
        detail: detail(runs.len(), runs_with, worst),
    }
}

/// `runs` holds each run's inversions.
fn no_inversions(runs: &[&[Inversion]]) -> Check {
    finding_check(
        NO_INVERSIONS,
        runs,
        |i| i.duration_ns,
        |runs, runs_with, worst| Detail::Inversions {
            runs,
            runs_with,
            worst,
        },
    )
}

/// A mutex wait ichnos could not judge may hide an inversion, so
/// "no inversion" only holds when every wait was resolved.
fn waits_resolved(unresolved: &[u64]) -> Check {
    let total: u64 = unresolved.iter().sum();
    Check {
        name: WAITS_RESOLVED,
        status: fail_if(total > 0),
        detail: Detail::Waits {
            runs: unresolved.len(),
            runs_with: unresolved.iter().filter(|&&n| n > 0).count(),
            unresolved: total,
        },
    }
}

/// `runs` holds each run's semaphore stalls. A semaphore has no owner, so
/// inheritance cannot fix these; the usual fix is a mutex.
fn no_sem_stalls(runs: &[&[SemStall]]) -> Check {
    finding_check(
        NO_SEM_STALLS,
        runs,
        |s| s.duration_ns,
        |runs, runs_with, worst| Detail::SemStalls {
            runs,
            runs_with,
            worst,
        },
    )
}

/// `runs` holds each run's message-passing inversions; the usual fix is a
/// channel without `_NTO_CHF_FIXED_PRIORITY`, so the server inherits.
fn no_ipc_inversions(runs: &[&[IpcInversion]]) -> Check {
    finding_check(
        NO_IPC_INVERSIONS,
        runs,
        |i| i.duration_ns,
        |runs, runs_with, worst| Detail::IpcInversions {
            runs,
            runs_with,
            worst,
        },
    )
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
