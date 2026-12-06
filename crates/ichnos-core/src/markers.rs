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

//! The markers a traced workload writes with `TraceEvent()`, and the codes
//! it writes them under. The latency analysis knows only the meanings; a
//! [`MarkerSchema`] in the [`Config`](crate::Config) maps codes to them.

/// What a user event means to the latency analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    /// Text: the workload's mode and settings; its writer is the run's process.
    RunStart,
    /// Text: its own summary line.
    RunSummary,
    /// Pair: sequence number, wake latency in µs.
    LoopStart,
    /// Pair: sequence number, response time in µs.
    LoopEnd,
    DeadlineMiss,
    /// Pair: role, sequence number.
    LockRequest,
    LockAcquired,
    LockReleased,
}

/// The user event code of each [`Marker`]: the contract between a workload
/// and the latency analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkerSchema {
    pub run_start: u16,
    pub run_summary: u16,
    pub loop_start: u16,
    pub loop_end: u16,
    pub deadline_miss: u16,
    pub lock_request: u16,
    pub lock_acquired: u16,
    pub lock_released: u16,
}

impl MarkerSchema {
    /// The codes of the ichnos demo workload (qnx/README.md and
    /// qnx/workload/src/markers.hpp).
    pub const DEMO: Self = Self {
        run_start: 1,
        run_summary: 2,
        loop_start: 10,
        loop_end: 11,
        deadline_miss: 12,
        lock_request: 20,
        lock_acquired: 21,
        lock_released: 22,
    };

    /// The marker written under `code`, if any.
    pub fn marker(&self, code: u16) -> Option<Marker> {
        let codes = [
            (self.run_start, Marker::RunStart),
            (self.run_summary, Marker::RunSummary),
            (self.loop_start, Marker::LoopStart),
            (self.loop_end, Marker::LoopEnd),
            (self.deadline_miss, Marker::DeadlineMiss),
            (self.lock_request, Marker::LockRequest),
            (self.lock_acquired, Marker::LockAcquired),
            (self.lock_released, Marker::LockReleased),
        ];
        codes.into_iter().find(|&(c, _)| c == code).map(|(_, m)| m)
    }
}

impl Default for MarkerSchema {
    fn default() -> Self {
        Self::DEMO
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_codes_name_each_marker_once() {
        let named: Vec<(u16, Marker)> = (0..64)
            .filter_map(|code| Some((code, MarkerSchema::DEMO.marker(code)?)))
            .collect();
        assert_eq!(
            named,
            [
                (1, Marker::RunStart),
                (2, Marker::RunSummary),
                (10, Marker::LoopStart),
                (11, Marker::LoopEnd),
                (12, Marker::DeadlineMiss),
                (20, Marker::LockRequest),
                (21, Marker::LockAcquired),
                (22, Marker::LockReleased),
            ]
        );
    }
}
