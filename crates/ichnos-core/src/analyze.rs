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

use crate::config::{Config, Scope};
use crate::fast_map::{FastMap, FastSet};
use crate::inversion::InversionFinder;
use crate::ipc::IpcFinder;
use crate::latency::{stats, Latency, Markers};
use crate::markers::Marker;
use crate::scope;
use crate::sem::SemStallFinder;
use crate::summary::{
    InversionTotals, MarkerStats, ProcessFacts, Summary, ThreadSummary, TraceFacts, WaitRecord,
    WaitTotals, SCHEMA_VERSION,
};
use crate::sync::SyncModel;
use crate::timeline::{ThreadKey, Timeline};
use crate::unjudged::UnjudgedWaits;
use ichnos_kev::{Event, EventKind, ProcessEvent, ThreadEvent, ThreadState, TraceHeader, UserData};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AnalysisError {
    #[error("no run-start marker (user event {code}) in the trace")]
    NoRunMarker { code: u16 },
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
    waits: FastMap<u32, WaitTotals>,
    unresolved: FastMap<u32, u64>,
    requeues: FastMap<u32, u64>,
    unjudged: FastMap<u32, UnjudgedWaits>,
    /// Threads whose open wait began before their first event.
    blocked_when_seen: FastSet<ThreadKey>,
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
            latency: Latency::new(config.markers),
            waits: FastMap::default(),
            unresolved: FastMap::default(),
            requeues: FastMap::default(),
            unjudged: FastMap::default(),
            blocked_when_seen: FastSet::default(),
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
                let run_start = self.config.markers.marker(event.code) == Some(Marker::RunStart);
                if run_start && matches!(data, UserData::Text(_)) {
                    self.run_pid.get_or_insert(writer.pid);
                }
                self.latency
                    .on_marker(writer, event.code, data, event.time.ns);
            }
            EventKind::Process(ProcessEvent::Destroy { pid, .. }) => {
                // a thread killed while blocked can go with no THDEAD of its
                // own, so the process's end is every thread's end
                for key in self.timeline.live_threads(*pid) {
                    let dead = ThreadEvent {
                        state: ThreadState::Dead,
                        pid: key.pid,
                        tid: key.tid,
                        sched: None,
                    };
                    self.on_state(&Event {
                        kind: EventKind::Thread(dead),
                        ..event.clone()
                    });
                }
            }
            _ => self.on_state(event),
        }
    }

    /// Feeds a thread or process event to the timeline and, for a thread
    /// state change, to every model and finder.
    fn on_state(&mut self, event: &Event) {
        let Some(t) = self.timeline.apply(event) else {
            return;
        };
        let change = self.sync.on_transition(&t);
        if let Some((wait, end_ns)) = change.ended {
            let mut record = WaitRecord::new(&wait, end_ns);
            record.open_at_start = self.blocked_when_seen.remove(&wait.waiter);
            self.waits.entry(wait.waiter.pid).or_default().add(record);
        }
        // blocked when first seen, or straight after creation (a new
        // thread runs before it can wait): the wait began before the trace
        if let Some(wait) = change
            .began
            .filter(|_| matches!(t.from, None | Some(ThreadState::Create)))
        {
            self.blocked_when_seen.insert(wait.waiter);
        }
        if let Some(wait) = change.began.filter(|b| b.is_unresolved_mutex()) {
            *self.unresolved.entry(wait.waiter.pid).or_default() += 1;
        }
        if let Some((wait, cause)) = change.began.and_then(|b| Some((b, b.unjudged?))) {
            self.unjudged.entry(wait.waiter.pid).or_default().add(cause);
        }
        if let Some(wait) = change.began.filter(|b| b.requeued) {
            *self.requeues.entry(wait.waiter.pid).or_default() += 1;
        }
        self.finder.on_transition(&t, &change, &self.timeline);
        self.stalls.on_transition(&t, &change);
        self.ipc.on_transition(&t);
        self.latency.on_transition(&t);
    }

    pub fn finish(self, header: &TraceHeader) -> Result<Summary, AnalysisError> {
        let pid = match self.config.scope {
            Scope::RunMarker => Some(self.run_pid.ok_or(AnalysisError::NoRunMarker {
                code: self.config.markers.run_start,
            })?),
            Scope::Pid(pid) => Some(pid),
            Scope::All => None,
            Scope::RunMarkerOrAll => self.run_pid,
        };
        let in_scope = |p: u32| pid.is_none_or(|want| want == p);
        let (threads, processes) = self.threads_and_processes(pid, in_scope);
        let unjudged = self.unjudged_in(in_scope);
        let process = pid.map(|p| self.process_facts(p));
        let (inversions, boosts, sem_stalls, ipc) =
            scope::findings(self.finder, self.stalls, self.ipc, self.end_ns, in_scope);
        let open = self.sync.open_waits();
        let waits = scope::waits(
            self.waits,
            open,
            &self.blocked_when_seen,
            self.end_ns,
            in_scope,
        );
        let markers = pid.or(self.run_pid).and_then(|p| self.latency.markers(p));
        Ok(Summary {
            schema_version: SCHEMA_VERSION,
            unresolved_mutex_waits: scope::sum(&self.unresolved, in_scope),
            condvar_requeues: scope::sum(&self.requeues, in_scope),
            unjudged_mutex_waits: unjudged,
            ipc_waits: scope::sum(&ipc.waits, in_scope),
            trace: trace_facts(header, self.events, self.start_ns, self.end_ns),
            process,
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

    /// The unjudged mutex waits of the processes `in_scope` admits.
    fn unjudged_in(&self, in_scope: impl Fn(u32) -> bool) -> UnjudgedWaits {
        let mut all = UnjudgedWaits::default();
        let kept = self.unjudged.iter().filter(|(p, _)| in_scope(**p));
        kept.for_each(|(_, w)| all.merge(w));
        all
    }

    /// Threads in scope by (pid, tid), and their processes when no single
    /// process was picked.
    fn threads_and_processes(
        &self,
        pid: Option<u32>,
        in_scope: impl Fn(u32) -> bool,
    ) -> (Vec<ThreadSummary>, Vec<ProcessFacts>) {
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
        let processes = match pid {
            Some(_) => Vec::new(),
            None => pids.into_iter().map(|p| self.process_facts(p)).collect(),
        };
        (threads, processes)
    }

    fn process_facts(&self, pid: u32) -> ProcessFacts {
        ProcessFacts {
            pid,
            name: self.timeline.process_name(pid).map(str::to_owned),
        }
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
