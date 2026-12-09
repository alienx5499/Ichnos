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

//! One function per subcommand: read the traces, print or write the result,
//! return the exit code.

use crate::{ci, doc, escape, export, gate, inversion_lines, load, report, Format};
use anyhow::{Context, Result};
use ichnos_core::{Baseline, Config, GateOptions};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub fn cmd_report(trace: &Path, format: Format, config: &Config) -> Result<ExitCode> {
    let summary = load::summarize(trace, config)?;
    let out = match format {
        Format::Text => doc::text(&report::report(trace, &summary)),
        Format::Md => doc::markdown(&report::report(trace, &summary)),
        Format::Json => escape::json(&serde_json::to_string_pretty(&summary)?) + "\n",
    };
    print!("{out}");
    Ok(ExitCode::SUCCESS)
}

pub fn cmd_inversions(trace: &Path, config: &Config) -> Result<ExitCode> {
    let summary = load::summarize(trace, config)?;
    for line in inversion_lines::inversion_lines(&summary) {
        println!("{line}");
    }
    Ok(ExitCode::SUCCESS)
}

pub fn cmd_baseline(traces: &[PathBuf], output: &Path, config: &Config) -> Result<ExitCode> {
    let summaries = load::summarize_all(traces, config)?;
    let baseline = Baseline::from_traces(traces, &summaries);
    let json = serde_json::to_string_pretty(&baseline)? + "\n";
    std::fs::write(output, json)
        .with_context(|| format!("{}: cannot write baseline", output.display()))?;
    eprintln!(
        "ichnos: baseline of {} trace(s) written to {}",
        traces.len(),
        output.display()
    );
    Ok(ExitCode::SUCCESS)
}

/// `annotate` adds GitHub workflow annotations for failed checks.
pub fn cmd_gate(
    traces: &[PathBuf],
    baseline: &Path,
    options: &GateOptions,
    junit: Option<&Path>,
    annotate: bool,
    config: &Config,
) -> Result<ExitCode> {
    let base = load::baseline(baseline)?;
    let summaries = load::summarize_all(traces, config)?;
    let checks = gate::lines(&ichnos_core::gate(&base, &summaries, options));
    print!("{}", gate::text(&checks, traces.len()));
    if annotate {
        print!("{}", ci::annotations(&checks));
    }
    if let Some(path) = junit {
        std::fs::write(path, ci::junit(&checks))
            .with_context(|| format!("{}: cannot write JUnit report", path.display()))?;
    }
    Ok(if gate::verdict(&checks).passed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

pub fn cmd_export(trace: &Path, output: &Path, config: &Config) -> Result<ExitCode> {
    let n = export::chrome(trace, output, config)?;
    eprintln!("ichnos: {n} records written to {}", output.display());
    Ok(ExitCode::SUCCESS)
}
