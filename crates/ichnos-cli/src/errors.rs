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

//! How `ichnos` words a failed read or analysis on the command line.

use anyhow::anyhow;
use ichnos_core::AnalysisError;

/// The analysis error with what to do about it on the command line.
pub fn with_hint(err: AnalysisError) -> anyhow::Error {
    match err {
        AnalysisError::NoRunMarker { .. } => anyhow!("{err}; choose a pid or all processes"),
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
