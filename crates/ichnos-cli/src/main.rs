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

//! `ichnos`: reports on QNX tracelogger traces and gates CI on them.
//! Exit codes: 0 pass, 1 regression or inversion found (gate), 2 usage or read error.
#![forbid(unsafe_code)]

mod chrome;
mod ci;
mod describe;
mod doc;
mod export;
mod gate;
mod load;
mod mcp;
mod report;
mod report_ipc;
#[cfg(feature = "tui")]
mod tui;
mod units;

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand, ValueEnum};
use ichnos_core::{Config, GateOptions, Scope};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "ichnos",
    version,
    about = "Find priority inversions and latency regressions in QNX tracelogger .kev files"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Summarise one trace: process, inversions, boosts, latency, worst waits.
    Report {
        trace: PathBuf,
        #[arg(long, value_enum, default_value_t = Format::Text)]
        format: Format,
        #[command(flatten)]
        analysis: AnalysisArgs,
    },
    /// Print one line per priority inversion.
    Inversions {
        trace: PathBuf,
        #[command(flatten)]
        analysis: AnalysisArgs,
    },
    /// Aggregate known-good traces into a baseline JSON file.
    Baseline {
        #[arg(required = true)]
        traces: Vec<PathBuf>,
        #[arg(short, long)]
        output: PathBuf,
        #[command(flatten)]
        analysis: AnalysisArgs,
    },
    /// Compare candidate traces with a baseline; exit 1 on regression.
    Gate {
        #[arg(required = true)]
        traces: Vec<PathBuf>,
        #[arg(long)]
        baseline: PathBuf,
        #[command(flatten)]
        rules: GateArgs,
        /// Write a JUnit XML report, one testcase per check.
        #[arg(long)]
        junit: Option<PathBuf>,
        #[command(flatten)]
        analysis: AnalysisArgs,
    },
    /// Write a trace as Chrome trace JSON, for ui.perfetto.dev.
    Export {
        trace: PathBuf,
        #[arg(long, value_enum, default_value_t = ExportFormat::Chrome)]
        format: ExportFormat,
        #[arg(short, long)]
        output: PathBuf,
        #[command(flatten)]
        analysis: AnalysisArgs,
    },
    /// Serve the analysis as Model Context Protocol tools on stdin and stdout.
    Mcp,
    /// Browse one trace in the terminal: inversions, latency, threads, gate.
    #[cfg(feature = "tui")]
    Tui {
        trace: PathBuf,
        /// Gate the trace against a baseline built from this trace.
        #[arg(long, conflicts_with = "baseline")]
        compare: Option<PathBuf>,
        /// Gate the trace against this baseline JSON file.
        #[arg(long)]
        baseline: Option<PathBuf>,
        #[command(flatten)]
        rules: GateArgs,
        #[command(flatten)]
        analysis: AnalysisArgs,
    },
}

#[derive(Args)]
struct GateArgs {
    /// Allowed growth of each metric's median over the baseline median.
    #[arg(long, default_value = "20%", value_parser = units::parse_percent)]
    max_regress: f64,
    /// Fail when any candidate trace has a priority inversion.
    #[arg(long)]
    fail_on_inversion: bool,
}

impl GateArgs {
    fn options(&self) -> GateOptions {
        GateOptions {
            max_regress: self.max_regress,
            fail_on_inversion: self.fail_on_inversion,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum ExportFormat {
    Chrome,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Text,
    Md,
    Json,
}

#[derive(Args)]
struct AnalysisArgs {
    /// Analyse this process instead of the one that wrote the run-start marker.
    #[arg(long, conflicts_with = "all")]
    pid: Option<u32>,
    /// Analyse all processes.
    #[arg(long)]
    all: bool,
    /// Ignore inversions and semaphore stalls shorter than this (e.g. 100us, 2ms).
    #[arg(long, default_value = "0", value_parser = units::parse_duration)]
    min_inversion: u64,
}

impl AnalysisArgs {
    fn config(&self) -> Config {
        Config::new(Scope::from_flags(self.pid, self.all), self.min_inversion)
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("ichnos: error: {}", message(&err));
            ExitCode::from(2)
        }
    }
}

/// The error chain on one line, without causes their parent already quotes
/// (an I/O error wrapper repeats the OS message).
fn message(err: &anyhow::Error) -> String {
    let mut parts: Vec<String> = Vec::new();
    for cause in err.chain().map(|c| c.to_string()) {
        if !parts.last().is_some_and(|last| last.contains(&cause)) {
            parts.push(cause);
        }
    }
    parts.join(": ")
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Command::Report {
            trace,
            format,
            analysis,
        } => {
            let summary = load::summarize(&trace, &analysis.config())?;
            let out = match format {
                Format::Text => doc::text(&report::report(&trace, &summary)),
                Format::Md => doc::markdown(&report::report(&trace, &summary)),
                Format::Json => doc::json(&serde_json::to_string_pretty(&summary)?) + "\n",
            };
            print!("{out}");
        }
        Command::Inversions { trace, analysis } => {
            let summary = load::summarize(&trace, &analysis.config())?;
            for line in report::inversion_lines(&summary) {
                println!("{line}");
            }
        }
        Command::Baseline {
            traces,
            output,
            analysis,
        } => {
            let summaries = load::summarize_all(&traces, &analysis.config())?;
            let baseline = load::new_baseline(&traces, &summaries);
            let json = serde_json::to_string_pretty(&baseline)? + "\n";
            std::fs::write(&output, json)
                .with_context(|| format!("{}: cannot write baseline", output.display()))?;
            eprintln!(
                "ichnos: baseline of {} trace(s) written to {}",
                traces.len(),
                output.display()
            );
        }
        Command::Gate {
            traces,
            baseline,
            rules,
            junit,
            analysis,
        } => {
            let base = load::baseline(&baseline)?;
            let summaries = load::summarize_all(&traces, &analysis.config())?;
            let raw = ichnos_core::gate(&base, &summaries, &rules.options());
            let checks = gate::lines(&raw);
            print!("{}", gate::text(&checks, traces.len()));
            if std::env::var("GITHUB_ACTIONS").is_ok_and(|v| v == "true") {
                print!("{}", ci::annotations(&checks));
            }
            if let Some(path) = junit {
                std::fs::write(&path, ci::junit(&checks))
                    .with_context(|| format!("{}: cannot write JUnit report", path.display()))?;
            }
            if !ichnos_core::passed(&raw) {
                return Ok(ExitCode::from(1));
            }
        }
        Command::Export {
            trace,
            format: ExportFormat::Chrome,
            output,
            analysis,
        } => {
            let n = export::chrome(&trace, &output, &analysis.config())?;
            eprintln!("ichnos: {n} records written to {}", output.display());
        }
        Command::Mcp => mcp::serve(std::io::stdin().lock(), std::io::stdout().lock())?,
        #[cfg(feature = "tui")]
        Command::Tui {
            trace,
            compare,
            baseline,
            rules,
            analysis,
        } => tui::run(
            &trace,
            compare.as_deref(),
            baseline.as_deref(),
            &rules.options(),
            &analysis.config(),
        )?,
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_flag_defaults_match_the_core_defaults() {
        let cli = Cli::try_parse_from(["ichnos", "gate", "a.kev", "--baseline", "b.json"]).unwrap();
        let Command::Gate { rules, .. } = cli.command else {
            panic!("not a gate command");
        };
        assert_eq!(rules.options(), GateOptions::default());
    }
}
