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

use ichnos_cli::cards::{cards, Card};
use ichnos_cli::doc::Block;
use ichnos_cli::{gate, report, splash};
use ichnos_core::{inversion_checks, Analyzer, Config, Scope, Summary};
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
    /// One per gate table row: whether that check failed.
    pub gate_failed: Vec<bool>,
    /// The gate's one-line result, e.g. `inversion gate: PASS`.
    pub verdict: String,
    pub passed: bool,
    /// The headline counts above the report.
    pub cards: Vec<Card>,
    /// Every field, as `ichnos report --format json` prints it.
    pub summary: Summary,
}

/// `name` is the file name shown in the report title.
#[wasm_bindgen]
pub fn analyze(name: &str, bytes: &[u8]) -> Result<String, JsError> {
    let analysis = analysis(name, bytes).map_err(|e| JsError::new(&e))?;
    serde_json::to_string(&analysis).map_err(|e| JsError::new(&e.to_string()))
}

/// The loader's frame `elapsed_ms` into the start splash on a `cols` x
/// `rows` grid, the paw fill picked by `seed`, as JSON rows of coloured
/// runs; `null` when the grid is too small for the smallest logo.
#[wasm_bindgen]
pub fn splash_frame(elapsed_ms: f64, cols: u16, rows: u16, seed: u32) -> String {
    // the cast saturates: negative or NaN is 0
    let grid = splash::frame(elapsed_ms as u64, cols, rows, u64::from(seed));
    serde_json::to_string(&grid).unwrap_or_else(|_| "null".into())
}

/// How long each splash frame shows, as in the terminal.
#[wasm_bindgen]
pub fn splash_frame_ms() -> u32 {
    splash::logo::FRAME_MS as u32
}

/// The report on `bytes`. A trace without the run-start marker is analysed
/// across all processes, since the page has no `--pid` or `--all` to ask for.
pub fn analysis(name: &str, bytes: &[u8]) -> Result<Analysis, String> {
    let summary = summarize(bytes)?;
    let checks = inversion_checks(std::slice::from_ref(&summary));
    let lines = gate::lines(&checks);
    let verdict = gate::verdict(&lines);
    let heading = format!("gate: {}", gate::verdict_words(verdict));
    Ok(Analysis {
        report: report::report(Path::new(name), &summary),
        verdict: format!("inversion {heading}"),
        gate: vec![
            Block::Heading(heading),
            Block::Table {
                header: gate::HEADER.to_vec(),
                rows: gate::rows(&lines),
            },
        ],
        gate_failed: lines.iter().map(gate::Line::failed).collect(),
        passed: verdict.passed(),
        cards: cards(&summary),
        summary,
    })
}

/// Streams the events into the analyser, as the CLI does, so the decoded
/// trace is never held whole. Like the CLI, any malformed event stops the
/// read rather than report on part of it.
fn summarize(bytes: &[u8]) -> Result<Summary, String> {
    let reader = SortedReader::open(|| Ok(Cursor::new(bytes)))
        .map_err(|e| format!("unreadable trace: {e}"))?;
    let header = reader.header().clone();
    let mut analyzer = Analyzer::new(Config::new(Scope::RunMarkerOrAll, 0));
    for event in reader {
        analyzer.push(&event.map_err(|e| format!("corrupt trace: {e}"))?);
    }
    analyzer.finish(&header).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests;
