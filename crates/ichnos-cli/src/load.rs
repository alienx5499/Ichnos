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

//! Reads trace files through the analyser, and baseline files: the file
//! side only, with each error naming the file.

use crate::errors::with_hint;
use anyhow::{anyhow, Context, Result};
use ichnos_core::{Analyzer, Baseline, Config, Summary, TraceError};
use ichnos_kev::{Event, KevError, SortedReader, TraceHeader};
use std::fs::File;
use std::path::{Path, PathBuf};

/// The summary of the trace at `path`; stops at the first malformed event.
pub fn summarize(path: &Path, config: &Config) -> Result<Summary> {
    let reader = reader(path)?;
    let header = reader.header().clone();
    ichnos_core::summarize(&header, reader, config).map_err(|err| match err {
        TraceError::Corrupt(err) => corrupt(path, err),
        TraceError::Analysis(err) => with_hint(err).context(cannot_analyse(path)),
    })
}

/// The summary of the events `analyzer` was given from `path`.
pub fn finish(analyzer: Analyzer, header: &TraceHeader, path: &Path) -> Result<Summary> {
    analyzer
        .finish(header)
        .map_err(with_hint)
        .with_context(|| cannot_analyse(path))
}

fn cannot_analyse(path: &Path) -> String {
    format!("{}: cannot analyse", path.display())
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
    event.map_err(|err| corrupt(path, err))
}

fn corrupt(path: &Path, err: KevError) -> anyhow::Error {
    anyhow::Error::new(err).context(format!("{}: corrupt trace", path.display()))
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
