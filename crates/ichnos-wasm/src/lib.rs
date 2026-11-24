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

//! The browser playground's entry: a trace's bytes in, the `ichnos report`
//! blocks and the inversion gate out, as JSON. Nothing here analyses or
//! words anything itself; it wires the reader, the analysis and the report.
#![forbid(unsafe_code)]

use ichnos_cli::doc::Block;
use ichnos_cli::{gate, report};
use ichnos_core::{analyze, AnalysisError, Baseline, Config, GateOptions, Scope, Status, Summary};
use ichnos_kev::SortedReader;
use serde::Serialize;
use std::io::Cursor;
use std::path::Path;
use wasm_bindgen::prelude::*;

/// What the page shows for one trace.
#[derive(Serialize)]
pub struct Analysis {
    /// The `ichnos report` blocks, as the CLI prints them.
    pub report: Vec<Block>,
    /// The inversion checks of `ichnos gate --fail-on-inversion`.
    pub gate: Vec<Block>,
    pub passed: bool,
    /// Every field, as `ichnos report --format json` prints it.
    pub summary: Summary,
}

/// `name` is the file name shown in the report title.
#[wasm_bindgen]
pub fn analyse(name: &str, bytes: &[u8]) -> Result<String, JsError> {
    let analysis = analysis(name, bytes).map_err(|e| JsError::new(&e))?;
    serde_json::to_string(&analysis).map_err(|e| JsError::new(&e.to_string()))
}

/// The report on `bytes`. A trace without the run-start marker is analysed
/// across all processes, since the page has no `--pid` or `--all` to ask for.
pub fn analysis(name: &str, bytes: &[u8]) -> Result<Analysis, String> {
    let summary = match summarize(bytes, Scope::RunMarker)? {
        Ok(summary) => summary,
        Err(AnalysisError::NoRunMarker) => {
            summarize(bytes, Scope::All)?.map_err(|e| e.to_string())?
        }
    };
    let (gate, passed) = inversion_gate(&summary);
    Ok(Analysis {
        report: report::report(Path::new(name), &summary),
        gate,
        passed,
        summary,
    })
}

/// The outer error says why the bytes are not a readable trace; like the
/// CLI, any malformed event stops the read rather than report on part of it.
fn summarize(bytes: &[u8], scope: Scope) -> Result<Result<Summary, AnalysisError>, String> {
    let reader = SortedReader::open(|| Ok(Cursor::new(bytes)))
        .map_err(|e| format!("unreadable trace: {e}"))?;
    let header = reader.header().clone();
    let events = reader
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("corrupt trace: {e}"))?;
    Ok(analyze(&header, events, &Config::new(scope, 0)))
}

/// The gate needs no baseline for its inversion checks; the metric checks
/// it skips without one are left out.
fn inversion_gate(summary: &Summary) -> (Vec<Block>, bool) {
    let base = Baseline::new(String::new(), Vec::new(), &[]);
    let options = GateOptions {
        fail_on_inversion: true,
        ..GateOptions::default()
    };
    let checks: Vec<_> = ichnos_core::gate(&base, std::slice::from_ref(summary), &options)
        .into_iter()
        .filter(|c| c.status != Status::Skip)
        .collect();
    let lines = gate::lines(&checks);
    let verdict = gate::verdict(&lines);
    let blocks = vec![
        Block::Heading(format!("gate: {}", gate::verdict_words(verdict))),
        Block::Table {
            header: gate::HEADER.to_vec(),
            rows: gate::rows(&lines),
        },
    ];
    (blocks, verdict.passed())
}

#[cfg(test)]
mod tests;
