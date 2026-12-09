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

//! Scoring for repeat captures. A group folder is named `<case>-smp<N>`; a
//! broken case (`bad`, `ipc-bad`, `sem`) is caught when ichnos reports at least
//! one inversion, message-passing inversion or semaphore stall, and a fixed case
//! is a false alarm when it reports any. Any other case, such as a `stock-<load>`
//! capture of stock QNX tools, counts as fixed.
#![forbid(unsafe_code)]

use ichnos_core::Summary;

/// The cases whose program has the bug.
const BROKEN: [&str; 3] = ["bad", "ipc-bad", "sem"];

/// One capture group: the demo case and the number of CPUs it ran on.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Group {
    pub case: String,
    pub cpus: u8,
}

impl Group {
    /// Parses a folder name such as `ipc-bad-smp4`.
    pub fn parse(name: &str) -> Option<Self> {
        let (case, cpus) = name.rsplit_once("-smp")?;
        Some(Self {
            case: case.to_owned(),
            cpus: cpus.parse().ok()?,
        })
    }

    pub fn broken(&self) -> bool {
        BROKEN.contains(&self.case.as_str())
    }
}

/// What ichnos found in one trace, next to what the program measured itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Score {
    pub inversions: usize,
    pub ipc_inversions: usize,
    pub sem_stalls: usize,
    pub boosts: usize,
    pub misses: Option<u64>,
    pub max_lock_wait_us: Option<u64>,
    pub events: u64,
    /// ichnos's own worst mutex wait, whole microseconds.
    pub worst_mutex_wait_us: Option<u64>,
    pub unresolved_mutex_waits: u64,
}

impl Score {
    pub fn of(summary: &Summary) -> Self {
        let line = summary.run_summary.as_deref().unwrap_or("");
        Self {
            inversions: summary.inversions.len(),
            ipc_inversions: summary.ipc_inversions.len(),
            sem_stalls: summary.sem_stalls.len(),
            boosts: summary.boosts.len() + summary.ipc_boosts.len(),
            misses: field(line, "misses"),
            max_lock_wait_us: field(line, "max_lock_wait_us"),
            events: summary.trace.events,
            worst_mutex_wait_us: summary
                .waits
                .mutex
                .worst
                .as_ref()
                .map(|w| w.duration_ns / 1000),
            unresolved_mutex_waits: summary.unresolved_mutex_waits,
        }
    }

    pub fn found(&self) -> usize {
        self.inversions + self.ipc_inversions + self.sem_stalls
    }

    /// True when ichnos agrees with the case: findings on a broken run, none on a fixed one.
    pub fn correct(&self, group: &Group) -> bool {
        (self.found() > 0) == group.broken()
    }
}

/// Reads and scores one trace: the process that wrote the run marker, or every process when there is none.
pub fn read_score(path: &std::path::Path) -> Result<Score, String> {
    let shown = path.display();
    let reader = ichnos_kev::SortedReader::from_path(path).map_err(|e| format!("{shown}: {e}"))?;
    let header = reader.header().clone();
    let config = ichnos_core::Config::new(ichnos_core::Scope::RunMarkerOrAll, 0);
    let summary =
        ichnos_core::summarize(&header, reader, &config).map_err(|e| format!("{shown}: {e}"))?;
    Ok(Score::of(&summary))
}

/// The value of `key=` in the demo's run summary line.
pub fn field(line: &str, key: &str) -> Option<u64> {
    line.split_whitespace()
        .find_map(|word| word.strip_prefix(key)?.strip_prefix('=')?.parse().ok())
}

/// Running totals for one group.
#[derive(Debug, Default)]
pub struct Tally {
    pub runs: usize,
    pub correct: usize,
    waits_us: Vec<u64>,
}

impl Tally {
    pub fn add(&mut self, group: &Group, score: &Score) {
        self.runs += 1;
        self.correct += usize::from(score.correct(group));
        self.waits_us.extend(score.max_lock_wait_us);
    }

    /// Median of the program's own worst lock wait over the runs (a real run when the count is odd).
    pub fn median_wait_us(&self) -> Option<u64> {
        ichnos_core::Spread::of(self.waits_us.iter().copied().map(Some)).map(|s| s.median)
    }
}

/// The 95% upper bound on a failure rate after `runs` runs with no failure ("rule of three").
pub fn zero_failure_bound(runs: usize) -> f64 {
    3.0 / runs as f64
}

/// The bound as a percentage rounded up to two decimals, so "under" stays true (0.65 for 462 runs).
pub fn zero_failure_bound_percent(runs: usize) -> f64 {
    (10_000.0 * zero_failure_bound(runs)).ceil() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_parse_from_folder_names() {
        let g = Group::parse("ipc-bad-smp4").unwrap();
        assert_eq!((g.case.as_str(), g.cpus, g.broken()), ("ipc-bad", 4, true));
        assert!(!Group::parse("fixed-smp2").unwrap().broken());
        assert!(Group::parse("bad").is_none());
        assert!(Group::parse("bad-smpx").is_none());
    }

    #[test]
    fn summary_fields_are_read_by_key() {
        let line = "ichnos-demo mode=bad loops=300 misses=16 max_lock_wait_us=25057";
        assert_eq!(field(line, "misses"), Some(16));
        assert_eq!(field(line, "max_lock_wait_us"), Some(25057));
        assert_eq!(field(line, "lock_wait_us"), None);
    }

    #[test]
    fn bound_percent_rounds_up_to_two_decimals() {
        assert_eq!(zero_failure_bound_percent(462), 0.65);
        assert_eq!(zero_failure_bound_percent(308), 0.98);
        assert_eq!(zero_failure_bound_percent(107), 2.81);
        assert_eq!(zero_failure_bound_percent(300), 1.0);
    }

    #[test]
    fn median_is_a_real_run_for_odd_counts() {
        let group = Group::parse("bad-smp2").unwrap();
        let mut tally = Tally::default();
        for wait in [30, 10, 20] {
            let score = Score {
                inversions: 1,
                ipc_inversions: 0,
                sem_stalls: 0,
                boosts: 0,
                misses: Some(1),
                max_lock_wait_us: Some(wait),
                events: 0,
                worst_mutex_wait_us: None,
                unresolved_mutex_waits: 0,
            };
            tally.add(&group, &score);
        }
        assert_eq!(
            (tally.runs, tally.correct, tally.median_wait_us()),
            (3, 3, Some(20))
        );
    }
}
