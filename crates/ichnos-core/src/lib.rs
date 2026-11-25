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

//! Finds priority inversions and measures latency in QNX trace events.
//!
//! Takes the events `ichnos-kev` reads, in time order, and does no I/O:
//!
//! ```no_run
//! use ichnos_core::{analyze, Config};
//! use ichnos_kev::SortedReader;
//!
//! let reader = SortedReader::from_path("inversion-bad.kev")?;
//! let header = reader.header().clone();
//! let events = reader.collect::<Result<Vec<_>, _>>()?;
//! let summary = analyze(&header, events, &Config::default())?;
//! for inv in &summary.inversions {
//!     println!("tid {} waited {} ns while tid {} ran", inv.waiter.tid, inv.duration_ns, inv.medium.tid);
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
#![forbid(unsafe_code)]

mod analyze;
mod episode;
mod gate;
mod inversion;
mod ipc;
mod ipc_link;
mod lanes;
mod latency;
mod metrics;
mod runs;
mod scope;
mod sem;
mod summary;
mod sync;
mod timeline;

pub use analyze::{analyze, AnalysisError, Analyzer, Config, Scope};
pub use gate::{
    gate, inversion_checks, metric_checks, passed, Check, Detail, GateOptions, Status, Verdict,
    NO_INVERSIONS, NO_IPC_INVERSIONS, NO_SEM_STALLS, WAITS_RESOLVED,
};
pub use inversion::{Boost, Inversion, InversionFinder, ThreadPrio};
pub use ipc::{IpcBoost, IpcFinder, IpcFindings, IpcInversion};
pub use lanes::{lanes, Lane, LaneBuilder, Segment};
pub use latency::Marker;
pub use latency::{Latency, Markers, Stats};
pub use metrics::{
    spreads, Baseline, BaselineError, Metric, Spread, Unit, BASELINE_VERSION, METRICS,
};
pub use sem::{SemStall, SemStallFinder};
pub use summary::{
    InversionTotals, MarkerStats, ProcessFacts, Summary, ThreadSummary, TraceFacts, WaitRecord,
    WaitStat, WaitTotals, SCHEMA_VERSION,
};
pub use sync::{Change, SyncKind, SyncModel, Wait};
pub use timeline::{ThreadInfo, ThreadKey, Timeline, Transition};
