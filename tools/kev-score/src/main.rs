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

//! `kev-score <dir>`: scores every `<case>-smp<N>/<case>-<run>.kev` under
//! `dir`, writes one row per trace to `dir/results.csv` and prints the totals.
#![forbid(unsafe_code)]

use kev_score::{read_score, zero_failure_bound_percent, Group, Score, Tally};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir] = args.as_slice() else {
        eprintln!("usage: kev-score <dir of <case>-smp<N> folders>");
        return ExitCode::from(2);
    };
    match run(Path::new(dir)) {
        Ok(table) => {
            print!("{table}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("kev-score: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(dir: &Path) -> Result<String, String> {
    let mut csv = String::from("group,case,cpus,run,broken,inversions,ipc_inversions,sem_stalls,boosts,found,misses,max_lock_wait_us,correct,events,worst_mutex_wait_us,unresolved_mutex_waits\n");
    let mut tallies: BTreeMap<Group, Tally> = BTreeMap::new();
    for (group, path) in groups(dir)? {
        for (run, trace) in traces(&path)? {
            let score = read_score(&trace)?;
            push_row(&mut csv, &group, run, &score);
            tallies
                .entry(group.clone())
                .or_default()
                .add(&group, &score);
        }
    }
    let out = dir.join("results.csv");
    fs::write(&out, csv).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(table(&tallies))
}

/// The group folders under `dir`, in name order.
fn groups(dir: &Path) -> Result<Vec<(Group, PathBuf)>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut found: Vec<_> = entries
        .filter_map(Result::ok)
        .filter_map(|e| Some((Group::parse(e.file_name().to_str()?)?, e.path())))
        .collect();
    found.sort();
    Ok(found)
}

/// The traces in one group folder, by run number.
fn traces(dir: &Path) -> Result<Vec<(u32, PathBuf)>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut found: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "kev"))
        .filter_map(|p| {
            Some((
                p.file_stem()?.to_str()?.rsplit_once('-')?.1.parse().ok()?,
                p,
            ))
        })
        .collect();
    found.sort();
    Ok(found)
}

fn push_row(csv: &mut String, group: &Group, run: u32, s: &Score) {
    let opt = |v: Option<u64>| v.map_or(String::new(), |v| v.to_string());
    let _ = writeln!(
        csv,
        "{}-smp{},{},{},{run},{},{},{},{},{},{},{},{},{},{},{},{}",
        group.case,
        group.cpus,
        group.case,
        group.cpus,
        group.broken(),
        s.inversions,
        s.ipc_inversions,
        s.sem_stalls,
        s.boosts,
        s.found(),
        opt(s.misses),
        opt(s.max_lock_wait_us),
        s.correct(group),
        s.events,
        opt(s.worst_mutex_wait_us),
        s.unresolved_mutex_waits,
    );
}

/// One row per group, then the caught and false-alarm totals with their bound.
fn table(tallies: &BTreeMap<Group, Tally>) -> String {
    let mut out = String::from("| case | cpus | runs | ichnos right | median worst lock wait (us) |\n|---|---|---|---|---|\n");
    let (mut broken, mut caught, mut fixed, mut quiet) = (0, 0, 0, 0);
    for (g, t) in tallies {
        let wait = t.median_wait_us().map_or("-".into(), |w| w.to_string());
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {wait} |",
            g.case, g.cpus, t.runs, t.correct
        );
        if g.broken() {
            (broken, caught) = (broken + t.runs, caught + t.correct);
        } else {
            (fixed, quiet) = (fixed + t.runs, quiet + t.correct);
        }
    }
    let _ = writeln!(
        out,
        "\ncaught {caught} of {broken} broken runs; {} false alarms in {fixed} fixed runs",
        fixed - quiet
    );
    // A bound only exists for a side with runs and no failures.
    let bound = |runs, right, what| {
        (runs > 0 && right == runs)
            .then(|| format!("{what} rate under {:.2}%", zero_failure_bound_percent(runs)))
    };
    let bounds: Vec<_> = [
        bound(broken, caught, "miss"),
        bound(fixed, quiet, "false-alarm"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !bounds.is_empty() {
        let _ = writeln!(out, "95% upper bound: {}", bounds.join(", "));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_prints_the_bounds_the_readme_quotes() {
        let mut tallies = BTreeMap::new();
        for (name, runs, found) in [("bad-smp2", 462, 1), ("fixed-smp2", 308, 0)] {
            let group = Group::parse(name).unwrap();
            let mut tally = Tally::default();
            let score = Score {
                inversions: found,
                ipc_inversions: 0,
                sem_stalls: 0,
                boosts: 0,
                misses: None,
                max_lock_wait_us: None,
                events: 0,
                worst_mutex_wait_us: None,
                unresolved_mutex_waits: 0,
            };
            for _ in 0..runs {
                tally.add(&group, &score);
            }
            tallies.insert(group, tally);
        }
        assert!(table(&tallies)
            .ends_with("95% upper bound: miss rate under 0.65%, false-alarm rate under 0.98%\n"));
    }
}
