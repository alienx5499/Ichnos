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

//! One pass over time-ordered events feeds the timeline, the sync model, the
//! inversion finder and the latency counters; `finish` picks the process.
//! Everything is analysed for every process because the run-start marker
//! that names the process can come late in the trace.

use crate::inversion::InversionFinder;
use crate::ipc::IpcFinder;
use crate::latency::{stats, Latency, Markers, RUN_START};
use crate::sem::SemStallFinder;
use crate::summary::{
    InversionTotals, MarkerStats, ProcessFacts, Summary, ThreadSummary, TraceFacts, WaitRecord,
    WaitTotals, SCHEMA_VERSION,
};
use crate::sync::SyncModel;
use crate::timeline::{ThreadKey, Timeline};
use ichnos_kev::{Event, EventKind, ThreadState, TraceHeader, UserData};
use std::collections::{HashMap, HashSet};
use thiserror::Error;

/// Which process the summary covers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Scope {
    /// The process that wrote the first run-start marker (user event 1).
    #[default]
    RunMarker,
    Pid(u32),
    All,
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
}

impl Config {
    pub const fn new(scope: Scope, min_inversion_ns: u64) -> Self {
        Self {
            scope,
            min_inversion_ns,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AnalysisError {
    #[error("no run-start marker (user event 1) in the trace")]
    NoRunMarker,
}

/// Analyses a whole trace; events must be in time order (`SortedReader`).
pub fn analyze(
    header: &TraceHeader,
    events: impl IntoIterator<Item = Event>,
    config: &Config,
) -> Result<Summary, AnalysisError> {
    let mut analyzer = Analyzer::new(*config);
    for event in events {
        analyzer.push(&event);
    }
    analyzer.finish(header)
}

/// The streaming form of [`analyze`], for callers that handle read errors.
#[derive(Debug)]
pub struct Analyzer {
    config: Config,
    timeline: Timeline,
    sync: SyncModel,
    finder: InversionFinder,
    stalls: SemStallFinder,
    ipc: IpcFinder,
    latency: Latency,
    waits: HashMap<u32, WaitTotals>,
    unresolved: HashMap<u32, u64>,
    requeues: HashMap<u32, u64>,
    /// Threads whose open wait began before their first event.
    blocked_when_seen: HashSet<ThreadKey>,
    run_pid: Option<u32>,
    events: u64,
    start_ns: Option<u64>,
    end_ns: u64,
}

impl Analyzer {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            timeline: Timeline::default(),
            sync: SyncModel::default(),
            finder: InversionFinder::new(config.min_inversion_ns),
            stalls: SemStallFinder::new(config.min_inversion_ns),
            ipc: IpcFinder::new(config.min_inversion_ns),
            latency: Latency::default(),
            waits: HashMap::new(),
            unresolved: HashMap::new(),
            requeues: HashMap::new(),
            blocked_when_seen: HashSet::new(),
            run_pid: None,
            events: 0,
            start_ns: None,
            end_ns: 0,
        }
    }

    pub fn push(&mut self, event: &Event) {
        self.events += 1;
        self.start_ns.get_or_insert(event.time.ns);
        self.end_ns = self.end_ns.max(event.time.ns);
        let writer = self.timeline.running_on(event.cpu);
        match &event.kind {
            EventKind::KernelCall(call) => {
                self.sync
                    .on_kernel_call(event.cpu, call, writer, &self.timeline);
                self.ipc
                    .on_kernel_call(event.cpu, event.time.ns, call, writer);
            }
            EventKind::User(data) => {
                let Some(writer) = writer else { return };
                if event.code == RUN_START && matches!(data, UserData::Text(_)) {
                    self.run_pid.get_or_insert(writer.pid);
                }
                self.latency
                    .on_marker(writer, event.code, data, event.time.ns);
            }
            _ => {
                let Some(t) = self.timeline.apply(event) else {
                    return;
                };
                let change = self.sync.on_transition(&t);
                if let Some((block, end_ns)) = change.ended {
                    let mut record = WaitRecord::new(&block, end_ns);
                    record.open_at_start = self.blocked_when_seen.remove(&block.waiter);
                    self.waits.entry(block.waiter.pid).or_default().add(record);
                }
                // blocked when first seen, or straight after creation (a new
                // thread runs before it can wait): the wait began before the trace
                if let Some(block) = change
                    .began
                    .filter(|_| matches!(t.from, None | Some(ThreadState::Create)))
                {
                    self.blocked_when_seen.insert(block.waiter);
                }
                if let Some(block) = change.began.filter(|b| b.is_unresolved_mutex()) {
                    *self.unresolved.entry(block.waiter.pid).or_default() += 1;
                }
                if let Some(block) = change.began.filter(|b| b.requeued) {
                    *self.requeues.entry(block.waiter.pid).or_default() += 1;
                }
                self.finder.on_transition(&t, &change, &self.timeline);
                self.stalls.on_transition(&t, &change);
                self.ipc.on_transition(&t);
                self.latency.on_transition(&t);
            }
        }
    }

    pub fn finish(self, header: &TraceHeader) -> Result<Summary, AnalysisError> {
        let pid = match self.config.scope {
            Scope::RunMarker => Some(self.run_pid.ok_or(AnalysisError::NoRunMarker)?),
            Scope::Pid(pid) => Some(pid),
            Scope::All => None,
        };
        let in_scope = |p: u32| pid.map_or(true, |want| want == p);
        let (mut inversions, mut boosts) = self.finder.finish(self.end_ns);
        inversions.retain(|i| in_scope(i.waiter.pid));
        boosts.retain(|b| in_scope(b.waiter.pid));
        let mut sem_stalls = self.stalls.finish(self.end_ns);
        sem_stalls.retain(|s| in_scope(s.waiter.pid));
        let mut ipc = self.ipc.finish(self.end_ns);
        ipc.inversions.retain(|i| in_scope(i.client.pid));
        ipc.boosts.retain(|b| in_scope(b.client.pid));

        let mut waits = WaitTotals::default();
        for (_, totals) in self.waits.into_iter().filter(|(p, _)| in_scope(*p)) {
            waits.merge(totals);
        }
        // still blocked when the trace ends: the wait lasted at least this long
        for block in self.sync.open_blocks() {
            if in_scope(block.waiter.pid) {
                let mut record = WaitRecord::new(&block, self.end_ns);
                record.open_at_start = self.blocked_when_seen.contains(&block.waiter);
                record.open_at_end = true;
                waits.add(record);
            }
        }
        let in_scope_sum = |counts: &HashMap<u32, u64>| -> u64 {
            counts
                .iter()
                .filter(|(p, _)| in_scope(**p))
                .map(|(_, n)| n)
                .sum()
        };

        let mut threads: Vec<ThreadSummary> = self
            .timeline
            .threads()
            .filter(|(key, _)| in_scope(key.pid))
            .map(|(key, info)| ThreadSummary {
                pid: key.pid,
                tid: key.tid,
                name: info.name.clone(),
                priority: info.priority,
                policy: info.policy,
                wakeup: self.latency.wakeup(*key),
            })
            .collect();
        threads.sort_by_key(|t| (t.pid, t.tid));
        let mut pids: Vec<u32> = threads.iter().map(|t| t.pid).collect();
        pids.dedup();
        let process = |pid: u32| ProcessFacts {
            pid,
            name: self.timeline.process_name(pid).map(str::to_owned),
        };
        let processes = match pid {
            Some(_) => Vec::new(),
            None => pids.into_iter().map(process).collect(),
        };

        let markers_pid = pid.or(self.run_pid);
        let markers = markers_pid.and_then(|p| self.latency.markers(p));
        Ok(Summary {
            schema_version: SCHEMA_VERSION,
            unresolved_mutex_waits: in_scope_sum(&self.unresolved),
            condvar_requeues: in_scope_sum(&self.requeues),
            ipc_waits: in_scope_sum(&ipc.waits),
            trace: trace_facts(header, self.events, self.start_ns, self.end_ns),
            process: pid.map(process),
            run_start: markers.and_then(|m| m.run_start.clone()),
            run_summary: markers.and_then(|m| m.run_summary.clone()),
            inversion_totals: InversionTotals::of(&inversions),
            inversions,
            boosts,
            sem_stalls,
            ipc_inversions: ipc.inversions,
            ipc_boosts: ipc.boosts,
            markers: markers.map(marker_stats).unwrap_or_default(),
            waits,
            threads,
            processes,
        })
    }
}

fn marker_stats(m: &Markers) -> MarkerStats {
    MarkerStats {
        loops: m.loops,
        deadline_misses: m.deadline_misses,
        wake_latency: stats(&m.wake_latency),
        response: stats(&m.response),
        lock_wait: stats(&m.lock_wait),
    }
}

fn trace_facts(header: &TraceHeader, events: u64, start: Option<u64>, end_ns: u64) -> TraceFacts {
    let text = |v: Option<&str>| v.map(str::to_owned);
    TraceFacts {
        cpu_num: header.cpu_num,
        cycles_per_sec: header.cycles_per_sec,
        sysname: text(header.sysname()),
        release: text(header.release()),
        machine: text(header.machine()),
        nodename: text(header.nodename()),
        events,
        start_ns: start.unwrap_or(0),
        end_ns,
    }
}
