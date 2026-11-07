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

//! Gate checks in words, printed as text; `ci` prints them for CI.

use crate::doc::{self, Block};
use crate::units::ns;
use ichnos_core::{Check, Detail, Status, Unit};

/// One check with its detail written out.
pub struct Line {
    pub name: &'static str,
    pub status: Status,
    pub message: String,
}

impl Line {
    pub fn failed(&self) -> bool {
        self.status == Status::Fail
    }
}

pub fn lines(checks: &[Check]) -> Vec<Line> {
    checks
        .iter()
        .map(|c| Line {
            name: c.name,
            status: c.status,
            message: message(&c.detail),
        })
        .collect()
}

fn message(detail: &Detail) -> String {
    match detail {
        Detail::NotInBaseline => "not in the baseline".to_string(),
        Detail::NotInCandidate => "not in the candidate traces".to_string(),
        Detail::Compared {
            unit,
            candidate,
            baseline_median,
            limit,
        } => {
            let show = |v: u64| match unit {
                Unit::Count => v.to_string(),
                Unit::Nanos => ns(v),
            };
            format!(
                "median {} (worst {}) vs baseline median {}, limit {}",
                show(candidate.median),
                show(candidate.worst),
                show(*baseline_median),
                show(*limit)
            )
        }
        Detail::Inversions {
            runs, worst: None, ..
        } => format!("no priority inversion in {runs} run(s)"),
        Detail::Inversions {
            runs,
            runs_with,
            worst: Some(i),
        } => format!(
            "{runs_with} of {runs} run(s) have priority inversions; worst {}: waiter tid {} prio {} blocked on mutex {:#x} held by tid {} prio {} while tid {} prio {} ran",
            ns(i.duration_ns),
            i.waiter.tid,
            i.waiter.priority,
            i.sync_p,
            i.owner.tid,
            i.owner.priority,
            i.medium.tid,
            i.medium.priority
        ),
        Detail::Waits {
            runs,
            unresolved: 0,
            ..
        } => format!("every mutex wait judged in {runs} run(s)"),
        Detail::Waits {
            runs,
            runs_with,
            unresolved,
        } => format!(
            "{runs_with} of {runs} run(s) have {unresolved} mutex wait(s) ichnos could not judge for inversion; record with tracelogger -w so waits carry the mutex, owner and priorities"
        ),
    }
}

pub fn text(lines: &[Line], runs: usize) -> String {
    let failed = lines.iter().filter(|c| c.failed()).count();
    let rows = lines
        .iter()
        .map(|c| {
            let status = match c.status {
                Status::Pass => "pass",
                Status::Fail => "FAIL",
                Status::Skip => "skip",
            };
            vec![status.into(), c.name.into(), c.message.clone()]
        })
        .collect();
    let verdict = if failed == 0 {
        "gate: PASS".to_string()
    } else {
        format!("gate: FAIL, {failed} of {} checks failed", lines.len())
    };
    let blocks = [
        Block::Title(format!("ichnos gate: {runs} candidate trace(s)")),
        Block::Table {
            header: vec!["result", "check", "detail"],
            rows,
        },
    ];
    doc::text(&blocks) + &verdict + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unjudged_waits_message() {
        let detail = Detail::Waits {
            runs: 3,
            runs_with: 2,
            unresolved: 3,
        };
        assert!(message(&detail).starts_with("2 of 3 run(s) have 3 mutex wait(s)"));
        let detail = Detail::Waits {
            runs: 2,
            runs_with: 0,
            unresolved: 0,
        };
        assert_eq!(message(&detail), "every mutex wait judged in 2 run(s)");
    }
}
