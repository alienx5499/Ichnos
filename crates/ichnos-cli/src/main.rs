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
mod commands;
mod export;
mod inversion_lines;
mod mcp;
// the library's tests use the rest of the builder
#[cfg(test)]
#[allow(dead_code)]
mod test_summary;
#[cfg(feature = "tui")]
mod tui;

use ichnos_cli::{describe, doc, gate, load, report, units};

use anyhow::Result;
use clap::{Args, Parser, Subcommand, ValueEnum};
use commands::{cmd_baseline, cmd_export, cmd_gate, cmd_inversions, cmd_report};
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
        /// Skip the logo at start and exit.
        #[arg(long)]
        no_splash: bool,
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
            // paths and trace text in the message may hold terminal control characters
            eprintln!("ichnos: error: {}", doc::clean(&message(&err)));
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

/// Gate findings become GitHub annotations when running in Actions.
fn in_github_actions() -> bool {
    std::env::var("GITHUB_ACTIONS").is_ok_and(|v| v == "true")
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Command::Report {
            trace,
            format,
            analysis,
        } => cmd_report(&trace, format, &analysis.config()),
        Command::Inversions { trace, analysis } => cmd_inversions(&trace, &analysis.config()),
        Command::Baseline {
            traces,
            output,
            analysis,
        } => cmd_baseline(&traces, &output, &analysis.config()),
        Command::Gate {
            traces,
            baseline,
            rules,
            junit,
            analysis,
        } => cmd_gate(
            &traces,
            &baseline,
            &rules.options(),
            junit.as_deref(),
            in_github_actions(),
            &analysis.config(),
        ),
        Command::Export {
            trace,
            format: ExportFormat::Chrome,
            output,
            analysis,
        } => cmd_export(&trace, &output, &analysis.config()),
        Command::Mcp => {
            mcp::serve(std::io::stdin().lock(), std::io::stdout().lock())?;
            Ok(ExitCode::SUCCESS)
        }
        #[cfg(feature = "tui")]
        Command::Tui {
            trace,
            compare,
            baseline,
            no_splash,
            rules,
            analysis,
        } => {
            tui::run(
                &trace,
                compare.as_deref(),
                baseline.as_deref(),
                &rules.options(),
                &analysis.config(),
                no_splash,
            )?;
            Ok(ExitCode::SUCCESS)
        }
    }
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

    #[cfg(feature = "tui")]
    #[test]
    fn tui_splash_is_on_unless_no_splash() {
        let no_splash = |args: &[&str]| {
            let cli = Cli::try_parse_from([&["ichnos", "tui", "a.kev"], args].concat()).unwrap();
            let Command::Tui { no_splash, .. } = cli.command else {
                panic!("not a tui command");
            };
            no_splash
        };
        assert!(!no_splash(&[]));
        assert!(no_splash(&["--no-splash"]));
    }
}
