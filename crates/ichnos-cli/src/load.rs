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

//! Reads a trace file and streams it through the analyser.

use anyhow::{Context, Result};
use ichnos_core::{Analyzer, Config, Summary};
use ichnos_kev::SortedReader;
use std::path::{Path, PathBuf};

/// Any malformed event stops the read: a report or gate on part of a trace
/// would look trustworthy without being so.
pub fn summarize(path: &Path, config: &Config) -> Result<Summary> {
    let shown = path.display();
    let reader = SortedReader::from_path(path).with_context(|| format!("{shown}: cannot read"))?;
    let header = reader.header().clone();
    let mut analyzer = Analyzer::new(*config);
    for event in reader {
        analyzer.push(&event.with_context(|| format!("{shown}: corrupt trace"))?);
    }
    analyzer
        .finish(&header)
        .with_context(|| format!("{shown}: cannot analyse"))
}

pub fn summarize_all(paths: &[PathBuf], config: &Config) -> Result<Vec<Summary>> {
    paths.iter().map(|p| summarize(p, config)).collect()
}
