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

//! Candidate runs against a baseline: one check per metric, printed as
//! text, GitHub annotations and JUnit XML.

use crate::doc::{self, Block};
use crate::metrics::{Baseline, Spread, Unit, METRICS};
use crate::units::ns;
use ichnos_core::Summary;

pub struct Options {
    pub max_regress: f64,
    pub fail_on_inversion: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Pass,
    Fail,
    Skip,
}

pub struct Check {
    pub name: &'static str,
    pub status: Status,
    pub message: String,
}

impl Check {
    pub fn failed(&self) -> bool {
        self.status == Status::Fail
    }
}

/// The median of the candidate runs must stay within `max_regress` of the
/// baseline median; medians keep one noisy QEMU run from deciding.
pub fn checks(base: &Baseline, runs: &[Summary], options: &Options) -> Vec<Check> {
    let mut out = Vec::new();
    if options.fail_on_inversion {
        out.push(no_inversions(runs));
        out.push(waits_resolved(
            &runs
                .iter()
                .map(|s| s.unresolved_mutex_waits)
                .collect::<Vec<_>>(),
        ));
    }
    for metric in METRICS {
        let show = |v: u64| match metric.unit {
            Unit::Count => v.to_string(),
            Unit::Nanos => ns(v),
        };
        let cand = Spread::of(runs.iter().map(metric.of));
        let (status, message) = match (base.metrics.get(metric.name), cand) {
            (None, _) => (Status::Skip, "not in the baseline".to_string()),
            (_, None) => (Status::Skip, "not in the candidate traces".to_string()),
            (Some(b), Some(c)) => {
                let limit = (b.median as f64 * (1.0 + options.max_regress)).floor() as u64;
                let status = if c.median > limit {
                    Status::Fail
                } else {
                    Status::Pass
                };
                let message = format!(
                    "median {} (worst {}) vs baseline median {}, limit {}",
                    show(c.median),
                    show(c.worst),
                    show(b.median),
                    show(limit)
                );
                (status, message)
            }
        };
        out.push(Check {
            name: metric.name,
            status,
            message,
        });
    }
    out
}

fn no_inversions(runs: &[Summary]) -> Check {
    let with = runs.iter().filter(|s| !s.inversions.is_empty()).count();
    let worst = runs
        .iter()
        .flat_map(|s| &s.inversions)
        .max_by_key(|i| i.duration_ns);
    let (status, message) = match worst {
        None => (Status::Pass, format!("no priority inversion in {} run(s)", runs.len())),
        Some(i) => (
            Status::Fail,
            format!(
                "{with} of {} run(s) have priority inversions; worst {}: waiter tid {} prio {} blocked on mutex {:#x} held by tid {} prio {} while tid {} prio {} ran",
                runs.len(),
                ns(i.duration_ns),
                i.waiter.tid,
                i.waiter.priority,
                i.sync_p,
                i.owner.tid,
                i.owner.priority,
                i.medium.tid,
                i.medium.priority
            ),
        ),
    };
    Check {
        name: "no_inversions",
        status,
        message,
    }
}

/// A mutex wait ichnos could not judge may hide an inversion, so
/// "no inversion" only holds when every wait was resolved.
fn waits_resolved(unresolved: &[u64]) -> Check {
    let with = unresolved.iter().filter(|&&n| n > 0).count();
    let total: u64 = unresolved.iter().sum();
    let (status, message) = if total == 0 {
        (
            Status::Pass,
            format!("every mutex wait judged in {} run(s)", unresolved.len()),
        )
    } else {
        (
            Status::Fail,
            format!(
                "{with} of {} run(s) have {total} mutex wait(s) ichnos could not judge for inversion; record with tracelogger -w so waits carry the mutex, owner and priorities",
                unresolved.len()
            ),
        )
    };
    Check {
        name: "waits_resolved",
        status,
        message,
    }
}

pub fn text(checks: &[Check], runs: usize) -> String {
    let failed = checks.iter().filter(|c| c.failed()).count();
    let rows = checks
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
        format!("gate: FAIL, {failed} of {} checks failed", checks.len())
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

/// GitHub workflow commands; their properties and data use `%` escapes.
pub fn annotations(checks: &[Check]) -> String {
    let escape = |s: &str, property: bool| {
        let s = s
            .replace('%', "%25")
            .replace('\r', "%0D")
            .replace('\n', "%0A");
        if property {
            s.replace(':', "%3A").replace(',', "%2C")
        } else {
            s
        }
    };
    checks
        .iter()
        .filter(|c| c.failed())
        .map(|c| {
            let title = format!("ichnos gate: {}", c.name);
            format!(
                "::error title={}::{}\n",
                escape(&title, true),
                escape(&c.message, false)
            )
        })
        .collect()
}

pub fn junit(checks: &[Check]) -> String {
    let count = |s: Status| checks.iter().filter(|c| c.status == s).count();
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites>\n  <testsuite name=\"ichnos gate\" tests=\"{}\" failures=\"{}\" skipped=\"{}\">\n",
        checks.len(),
        count(Status::Fail),
        count(Status::Skip)
    );
    for c in checks {
        let open = format!(
            "    <testcase classname=\"ichnos.gate\" name=\"{}\"",
            xml(c.name)
        );
        out += &match c.status {
            Status::Pass => format!(
                "{open}>\n      <system-out>{}</system-out>\n    </testcase>\n",
                xml(&c.message)
            ),
            Status::Fail => format!(
                "{open}>\n      <failure message=\"{}\"/>\n    </testcase>\n",
                xml(&c.message)
            ),
            Status::Skip => format!(
                "{open}>\n      <skipped message=\"{}\"/>\n    </testcase>\n",
                xml(&c.message)
            ),
        };
    }
    out + "  </testsuite>\n</testsuites>\n"
}

/// Text safe in XML 1.0 content and attributes: specials and line breaks as
/// references, characters XML 1.0 forbids dropped.
fn xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&apos;",
            '\t' | '\n' | '\r' => out += &format!("&#{};", u32::from(c)),
            '\u{0}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {}
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(status: Status, message: &str) -> Check {
        Check {
            name: "lock_wait_max_ns",
            status,
            message: message.into(),
        }
    }

    #[test]
    fn unjudged_waits_fail_the_gate() {
        assert_eq!(waits_resolved(&[0, 0]).status, Status::Pass);
        let c = waits_resolved(&[0, 2, 1]);
        assert!(c.failed());
        assert!(c.message.starts_with("2 of 3 run(s) have 3 mutex wait(s)"));
    }

    #[test]
    fn annotations_escape_and_skip_passes() {
        let checks = [
            check(Status::Pass, "ok"),
            check(Status::Fail, "50% up,\nbad"),
        ];
        assert_eq!(
            annotations(&checks),
            "::error title=ichnos gate%3A lock_wait_max_ns::50%25 up,%0Abad\n"
        );
    }

    #[test]
    fn junit_escapes_messages() {
        let xml = junit(&[check(Status::Fail, "a<b & \"c\"")]);
        assert!(xml.contains("failures=\"1\""));
        assert!(xml.contains("message=\"a&lt;b &amp; &quot;c&quot;\""));
        let xml = junit(&[check(Status::Pass, "x\r\n\u{1b}\u{0}'y'</system-out>")]);
        assert!(
            xml.contains("<system-out>x&#13;&#10;&apos;y&apos;&lt;/system-out&gt;</system-out>")
        );
    }

    #[test]
    fn annotation_text_cannot_start_a_command() {
        let checks = [check(Status::Fail, "x\r\n::error::pwned")];
        let out = annotations(&checks);
        assert_eq!(out.lines().count(), 1);
        assert!(out.ends_with("::x%0D%0A::error::pwned\n"));
    }
}
