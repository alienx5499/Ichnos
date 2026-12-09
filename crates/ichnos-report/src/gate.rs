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

use crate::describe::{inversion_sentence, thread, SEM_NO_OWNER};
use crate::doc::{self, Block};
use crate::units::{hex_or, ns};
use crate::unjudged::known_causes;
use ichnos_core::{Check, Detail, IpcInversion, SemStall, Spread, Status, Unit, Verdict};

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
        } => compared(*unit, candidate, *baseline_median, *limit),
        Detail::Inversions {
            runs, worst: None, ..
        } => format!("no priority inversion in {runs} run(s)"),
        Detail::Inversions {
            runs,
            runs_with,
            worst: Some(i),
        } => format!(
            "{runs_with} of {runs} run(s) have priority inversions; worst {}: {}",
            ns(i.duration_ns),
            inversion_sentence(i)
        ),
        Detail::Waits {
            runs,
            unresolved: 0,
            known,
            ..
        } if known.is_empty() => format!("every mutex wait judged in {runs} run(s)"),
        Detail::Waits {
            runs,
            unresolved: 0,
            known,
            ..
        } => format!(
            "no mutex wait left unjudged for a fixable reason in {runs} run(s); {}",
            known_causes(known)
        ),
        Detail::Waits {
            runs,
            runs_with,
            unresolved,
            known,
        } => {
            let fail = format!("{runs_with} of {runs} run(s) have {unresolved} mutex wait(s) with no thread priorities in the trace; record with tracelogger -w so waits carry the mutex, owner and priorities");
            match known.is_empty() {
                true => fail,
                false => format!("{fail}; {}", known_causes(known)),
            }
        }
        Detail::SemStalls {
            runs, worst: None, ..
        } => format!("no semaphore stall in {runs} run(s)"),
        Detail::SemStalls {
            runs,
            runs_with,
            worst: Some(s),
        } => sem_stalls(*runs, *runs_with, s),
        Detail::IpcInversions {
            runs, worst: None, ..
        } => format!("no message-passing inversion in {runs} run(s)"),
        Detail::IpcInversions {
            runs,
            runs_with,
            worst: Some(i),
        } => ipc_inversions(*runs, *runs_with, i),
    }
}

fn compared(unit: Unit, candidate: &Spread, baseline_median: u64, limit: u64) -> String {
    let show = |v: u64| match unit {
        Unit::Count => v.to_string(),
        Unit::Nanos => ns(v),
    };
    format!(
        "median {} (worst {}) vs baseline median {}, limit {}",
        show(candidate.median),
        show(candidate.max),
        show(baseline_median),
        show(limit)
    )
}

fn sem_stalls(runs: usize, runs_with: usize, s: &SemStall) -> String {
    let holder = s.likely_holder.map_or(String::new(), |h| {
        format!(", likely holder {} Ready", thread(&h))
    });
    format!(
        "{runs_with} of {runs} run(s) have semaphore stalls; worst {}: waiter {} on semaphore {} while {} ran{holder}; {SEM_NO_OWNER}",
        ns(s.duration_ns),
        thread(&s.waiter),
        hex_or(s.sync_p, "(unknown)"),
        thread(&s.medium),
    )
}

fn ipc_inversions(runs: usize, runs_with: usize, i: &IpcInversion) -> String {
    format!(
        "{runs_with} of {runs} run(s) have message-passing inversions; worst {}: client {} waited on server {}{} while {} ran; a channel without _NTO_CHF_FIXED_PRIORITY lets the server inherit",
        ns(i.duration_ns),
        thread(&i.client),
        thread(&i.server),
        i.chid.map_or(String::new(), |c| format!(" on channel {c}")),
        thread(&i.medium)
    )
}

/// A check's result as the gate table shows it; a failure stands out.
pub fn status_word(status: Status) -> &'static str {
    match status {
        Status::Pass => "pass",
        Status::Fail => "FAIL",
        Status::Skip => "skip",
    }
}

/// A check's result as JSON names it.
pub fn status_id(status: Status) -> &'static str {
    match status {
        Status::Pass => "pass",
        Status::Fail => "fail",
        Status::Skip => "skip",
    }
}

/// The one way every front end decides whether the gate passed.
pub fn verdict(lines: &[Line]) -> Verdict {
    Verdict::of(lines.iter().map(|l| l.status))
}

/// `PASS`, or `FAIL` with how many checks failed.
pub fn verdict_words(v: Verdict) -> String {
    if v.passed() {
        "PASS".to_string()
    } else {
        format!("FAIL, {} of {} checks failed", v.failed, v.total)
    }
}

/// One table row per check: result, name, message.
pub fn rows(lines: &[Line]) -> Vec<Vec<String>> {
    lines
        .iter()
        .map(|c| {
            vec![
                status_word(c.status).into(),
                c.name.into(),
                c.message.clone(),
            ]
        })
        .collect()
}

/// The gate table's columns, printed and in the TUI.
pub const HEADER: [&str; 3] = ["result", "check", "detail"];

pub fn text(lines: &[Line], runs: usize) -> String {
    let rows = rows(lines);
    let verdict = format!("gate: {}", verdict_words(verdict(lines)));
    let blocks = [
        Block::Title(format!("ichnos gate: {runs} candidate trace(s)")),
        Block::Table {
            header: HEADER.to_vec(),
            rows,
        },
    ];
    doc::text(&blocks) + &verdict + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use ichnos_core::UnjudgedWaits;

    #[test]
    fn unjudged_waits_message() {
        let detail = Detail::Waits {
            runs: 3,
            runs_with: 2,
            unresolved: 3,
            known: UnjudgedWaits::default(),
        };
        assert_eq!(
            message(&detail),
            "2 of 3 run(s) have 3 mutex wait(s) with no thread priorities in the trace; record with tracelogger -w so waits carry the mutex, owner and priorities"
        );
        let detail = Detail::Waits {
            runs: 2,
            runs_with: 0,
            unresolved: 0,
            known: UnjudgedWaits::default(),
        };
        assert_eq!(message(&detail), "every mutex wait judged in 2 run(s)");
    }

    #[test]
    fn known_causes_pass_and_are_named() {
        let known = UnjudgedWaits {
            owner_releasing: 3,
            kernel_moved: 2,
            ..UnjudgedWaits::default()
        };
        let detail = Detail::Waits {
            runs: 2,
            runs_with: 0,
            unresolved: 0,
            known,
        };
        assert_eq!(
            message(&detail),
            "no mutex wait left unjudged for a fixable reason in 2 run(s); 5 could not be judged for a known reason: 3 owner releasing the mutex as the lock call read it, 2 moved onto the mutex by the kernel with no lock call"
        );
    }

    #[test]
    fn sem_stall_message_says_no_inheritance_applies() {
        let prio = |tid, priority| ichnos_core::ThreadPrio {
            pid: 1,
            tid,
            priority,
        };
        let stall = ichnos_core::SemStall {
            sync_p: None,
            waiter: prio(4, 30),
            medium: prio(3, 20),
            likely_holder: None,
            start_ns: 0,
            duration_ns: 2_000_000,
            cpu: 0,
        };
        let detail = Detail::SemStalls {
            runs: 1,
            runs_with: 1,
            worst: Some(stall),
        };
        let text = message(&detail);
        assert!(text.contains("worst 2.00 ms: waiter tid 4 prio 30 on semaphore (unknown) while tid 3 prio 20 ran;"), "{text}");
        assert!(
            text.contains("no owner, so no priority inheritance applies; a mutex with PTHREAD_PRIO_INHERIT would bound the wait"),
            "{text}"
        );
    }
}
