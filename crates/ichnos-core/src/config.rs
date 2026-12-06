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

//! What an analysis covers and how it reads the workload's markers.

use crate::markers::MarkerSchema;

/// Which process the summary covers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Scope {
    /// The process that wrote the first run-start marker.
    #[default]
    RunMarker,
    Pid(u32),
    All,
    /// The run-start marker's process, or every process when there is none.
    RunMarkerOrAll,
}

impl Scope {
    /// A pid wins over `all`; with neither, the run-start marker decides.
    pub fn from_flags(pid: Option<u32>, all: bool) -> Self {
        match (pid, all) {
            (Some(pid), _) => Scope::Pid(pid),
            (None, true) => Scope::All,
            (None, false) => Scope::RunMarker,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Config {
    pub scope: Scope,
    /// Inversion episodes and semaphore stalls shorter than this are not reported.
    pub min_inversion_ns: u64,
    /// The workload's marker codes.
    pub markers: MarkerSchema,
}

impl Config {
    /// With the demo workload's markers.
    pub const fn new(scope: Scope, min_inversion_ns: u64) -> Self {
        Self {
            scope,
            min_inversion_ns,
            markers: MarkerSchema::DEMO,
        }
    }
}
