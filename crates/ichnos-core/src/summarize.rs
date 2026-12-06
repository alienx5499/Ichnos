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

//! A whole trace through the analyser, straight from the reader.

use crate::analyze::{analyze, AnalysisError};
use crate::config::Config;
use crate::summary::Summary;
use ichnos_kev::{Event, KevError, TraceHeader};
use thiserror::Error;

/// Why a trace has no summary.
#[derive(Debug, Error)]
pub enum TraceError {
    /// An event the reader could not decode.
    #[error("corrupt trace: {0}")]
    Corrupt(KevError),
    #[error(transparent)]
    Analysis(#[from] AnalysisError),
}

/// Streams `events` into an analyser for `config`. Any malformed event stops
/// the read: a report or gate on part of a trace would look trustworthy
/// without being so.
pub fn summarize(
    header: &TraceHeader,
    events: impl IntoIterator<Item = ichnos_kev::Result<Event>>,
    config: &Config,
) -> Result<Summary, TraceError> {
    let mut corrupt = None;
    let read = events
        .into_iter()
        .map_while(|event| event.map_err(|err| corrupt = Some(err)).ok());
    let summary = analyze(header, read, config);
    match corrupt {
        Some(err) => Err(TraceError::Corrupt(err)),
        None => Ok(summary?),
    }
}
