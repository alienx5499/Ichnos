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

//! Reads trace files through the analyser, and baseline files.

use anyhow::{anyhow, Context, Result};
use ichnos_core::{AnalysisError, Analyzer, Baseline, Config, Summary};
use ichnos_kev::{Event, SortedReader, TraceHeader};
use std::fs::File;
use std::path::{Path, PathBuf};

/// Any malformed event stops the read: a report or gate on part of a trace
/// would look trustworthy without being so.
pub fn summarize(path: &Path, config: &Config) -> Result<Summary> {
    let (header, events) = events(path)?;
    let mut analyzer = Analyzer::new(*config);
    for event in events {
        analyzer.push(&event?);
    }
    finish(analyzer, &header, path)
}

/// The summary of the events `analyzer` was given from `path`.
pub fn finish(analyzer: Analyzer, header: &TraceHeader, path: &Path) -> Result<Summary> {
    analyzer
        .finish(header)
        .map_err(with_hint)
        .with_context(|| format!("{}: cannot analyse", path.display()))
}

/// The trace's header and its events in time order. An unreadable file or a
/// malformed event is an error naming `path`; callers stop at the first one.
pub fn events(path: &Path) -> Result<(TraceHeader, impl Iterator<Item = Result<Event>> + '_)> {
    let reader = reader(path)?;
    let header = reader.header().clone();
    Ok((header, reader.map(move |e| checked(path, e))))
}

/// The sorted reader of `path`, for callers that also save checkpoints.
pub fn reader(path: &Path) -> Result<SortedReader<File>> {
    SortedReader::from_path(path).with_context(|| format!("{}: cannot read", path.display()))
}

/// One event read from `path`, its error naming the file.
pub fn checked(path: &Path, event: ichnos_kev::Result<Event>) -> Result<Event> {
    event.with_context(|| format!("{}: corrupt trace", path.display()))
}

/// The analysis error with what to do about it on the command line.
pub fn with_hint(err: AnalysisError) -> anyhow::Error {
    match err {
        AnalysisError::NoRunMarker => anyhow!("{err}; choose a pid or all processes"),
    }
}

/// The error chain on one line, without causes their parent already quotes
/// (an I/O error wrapper repeats the OS message).
pub fn message(err: &anyhow::Error) -> String {
    let mut parts: Vec<String> = Vec::new();
    for cause in err.chain().map(|c| c.to_string()) {
        if !parts.last().is_some_and(|last| last.contains(&cause)) {
            parts.push(cause);
        }
    }
    parts.join(": ")
}

pub fn summarize_all(paths: &[PathBuf], config: &Config) -> Result<Vec<Summary>> {
    paths.iter().map(|p| summarize(p, config)).collect()
}

/// A baseline of `summaries`, read from `paths`, stamped with this ichnos version.
pub fn new_baseline<P: AsRef<Path>>(paths: &[P], summaries: &[Summary]) -> Baseline {
    Baseline::new(
        format!("ichnos {}", env!("CARGO_PKG_VERSION")),
        paths
            .iter()
            .map(|p| p.as_ref().display().to_string())
            .collect(),
        summaries,
    )
}

pub fn baseline(path: &Path) -> Result<Baseline> {
    let shown = path.display();
    let text = std::fs::read_to_string(path).with_context(|| format!("{shown}: cannot read"))?;
    // the parser's detail can quote the file, which may not be ours (an MCP client picks it)
    let baseline: Baseline =
        serde_json::from_str(&text).map_err(|_| anyhow!("{shown}: not an ichnos baseline"))?;
    baseline.supported().with_context(|| shown.to_string())
}
