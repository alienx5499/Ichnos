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

//! The analyser's findings as slices, one fake process (track) per kind:
//! mutex inversions, message-passing inversions and semaphore stalls.

use super::{meta, Args, Record, INVERSIONS_PID};
use crate::units::{hex, ns_as_us};
use ichnos_core::{Inversion, IpcInversion, SemStall, ThreadPrio};
use serde::Serialize;
use std::borrow::Cow;

/// The fake process that holds the message-passing inversions track.
pub const IPC_PID: u32 = 0x7fff_fffe;
/// The fake process that holds the semaphore stalls track.
pub const SEM_PID: u32 = 0x7fff_fffd;

/// What the analysis found; empty when the trace could not be analysed.
#[derive(Debug, Default)]
pub struct Findings {
    pub inversions: Vec<Inversion>,
    pub ipc: Vec<IpcInversion>,
    pub sem: Vec<SemStall>,
}

/// Args of a `priority inversion` slice, in name order.
#[derive(Debug, Serialize)]
pub struct MutexArgs {
    chain_end: Option<ThreadPrio>,
    cpu: u8,
    duration_us: f64,
    medium: ThreadPrio,
    mutex: String,
    owner: ThreadPrio,
    waiter: ThreadPrio,
}

/// Args of a `message-passing inversion` slice, in name order.
#[derive(Debug, Serialize)]
pub struct IpcArgs {
    chid: Option<u32>,
    client: ThreadPrio,
    coid: Option<String>,
    cpu: u8,
    duration_us: f64,
    medium: ThreadPrio,
    server: ThreadPrio,
}

/// Args of a `semaphore stall` slice, in name order.
#[derive(Debug, Serialize)]
pub struct SemArgs {
    cpu: u8,
    duration_us: f64,
    likely_holder: Option<ThreadPrio>,
    medium: ThreadPrio,
    semaphore: Option<String>,
    waiter: ThreadPrio,
}

fn slice(name: &'static str, pid: u32, ts: f64, duration_ns: u64, args: Args) -> Record {
    Record {
        name: Cow::Borrowed(name),
        ph: "X",
        ts,
        dur: Some(ns_as_us(duration_ns)),
        pid,
        tid: pid,
        s: None,
        args,
    }
}

/// Appends one slice per finding, then the track names. `at` maps a trace
/// time to the export's microseconds. The mutex track is always named, as
/// earlier exports did; the other two only when they hold slices.
pub fn push(findings: &Findings, at: impl Fn(u64) -> f64, out: &mut Vec<Record>) {
    out.extend(findings.inversions.iter().map(|i| mutex(i, at(i.start_ns))));
    out.extend(findings.ipc.iter().map(|i| ipc(i, at(i.start_ns))));
    out.extend(findings.sem.iter().map(|s| sem(s, at(s.start_ns))));
    let name = |pid, name: &str| meta("process_name", pid, 0, name.to_owned());
    out.push(name(INVERSIONS_PID, "ichnos: inversions"));
    if !findings.ipc.is_empty() {
        out.push(name(IPC_PID, "ichnos: message passing"));
    }
    if !findings.sem.is_empty() {
        out.push(name(SEM_PID, "ichnos: semaphores"));
    }
}

fn mutex(inv: &Inversion, ts: f64) -> Record {
    let args = Args::Mutex(MutexArgs {
        chain_end: inv.chain_end,
        cpu: inv.cpu,
        duration_us: ns_as_us(inv.duration_ns),
        medium: inv.medium,
        mutex: hex(inv.sync_p),
        owner: inv.owner,
        waiter: inv.waiter,
    });
    slice(
        "priority inversion",
        INVERSIONS_PID,
        ts,
        inv.duration_ns,
        args,
    )
}

fn ipc(inv: &IpcInversion, ts: f64) -> Record {
    let args = Args::Ipc(IpcArgs {
        chid: inv.chid,
        client: inv.client,
        coid: inv.coid.map(hex),
        cpu: inv.cpu,
        duration_us: ns_as_us(inv.duration_ns),
        medium: inv.medium,
        server: inv.server,
    });
    slice(
        "message-passing inversion",
        IPC_PID,
        ts,
        inv.duration_ns,
        args,
    )
}

fn sem(stall: &SemStall, ts: f64) -> Record {
    let args = Args::Sem(SemArgs {
        cpu: stall.cpu,
        duration_us: ns_as_us(stall.duration_ns),
        likely_holder: stall.likely_holder,
        medium: stall.medium,
        semaphore: stall.sync_p.map(hex),
        waiter: stall.waiter,
    });
    slice("semaphore stall", SEM_PID, ts, stall.duration_ns, args)
}

#[cfg(test)]
#[path = "chrome_findings_tests.rs"]
mod tests;
