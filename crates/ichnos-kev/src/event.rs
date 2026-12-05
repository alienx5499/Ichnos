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

//! Typed events, the output of the reader.

use crate::kercall::KernelCall;
use crate::thread::ThreadState;

/// One decoded trace event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub cpu: u8,
    pub time: Timestamp,
    pub class: Class,
    /// Event number within the class, as recorded (10 bits).
    pub code: u16,
    /// Inserted by a process (e.g. `slogger2`) rather than the kernel.
    pub injected: bool,
    pub kind: EventKind,
    /// Byte offset of the event's first slot in the file.
    pub offset: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp {
    /// Full 64-bit clock value (`TRACE_CYCLES_PER_SEC` ticks since boot).
    pub cycles: u64,
    /// `cycles` converted to nanoseconds.
    pub ns: u64,
}

impl Timestamp {
    /// The 32-bit value stored in the slot, which `traceprinter` shows.
    pub fn lsb(&self) -> u32 {
        self.cycles as u32
    }
}

/// The control class number and its event codes (`_TRACE_CONTROL_*`).
pub(crate) const CONTROL_CLASS: u8 = 1;
/// TIME: its first data word is the high word of the CPU's clock.
pub const CONTROL_TIME: u16 = 1;
/// BUFFER: opens a kernel buffer; data words are its sequence number and slot count.
pub const CONTROL_BUFFER: u16 = 2;
pub(crate) const CONTROL_BUFFER_END: u16 = 4;
pub(crate) const CONTROL_DROPPED: u16 = 8;

/// The internal event class from the slot header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Class {
    Empty,
    Control,
    KernelCall,
    Interrupt,
    /// Thread state changes (codes below 64) and process events.
    ProcessThread,
    System,
    User,
    Comm,
    Quip,
    Security,
    Qvm,
    Pmu,
    Unknown(u8),
}

impl Class {
    pub fn from_raw(class: u8) -> Self {
        match class {
            0 => Self::Empty,
            CONTROL_CLASS => Self::Control,
            2 => Self::KernelCall,
            3 => Self::Interrupt,
            4 => Self::ProcessThread,
            5 => Self::System,
            6 => Self::User,
            7 => Self::Comm,
            8 => Self::Quip,
            9 => Self::Security,
            10 => Self::Qvm,
            11 => Self::Pmu,
            n => Self::Unknown(n),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventKind {
    Control(Control),
    KernelCall(KernelCall),
    Interrupt(Interrupt),
    Thread(ThreadEvent),
    Process(ProcessEvent),
    User(UserData),
    /// System, comm and other classes: the payload words as recorded.
    Other(Vec<u32>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Control {
    /// Clock MSB, emitted at buffer start and when the LSB rolls over.
    Time {
        msb: u32,
        lsb: u32,
    },
    Buffer {
        sequence: u32,
        num_events: u32,
    },
    BufferEnd,
    Dropped {
        count: u32,
    },
    Unknown(Vec<u32>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Interrupt {
    Deliver { intr_id: u32 },
    Unknown(Vec<u32>),
}

/// A thread entering a state. Wide mode adds the scheduling parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreadEvent {
    pub state: ThreadState,
    pub pid: u32,
    pub tid: u32,
    pub sched: Option<Sched>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sched {
    pub priority: u32,
    pub policy: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessEvent {
    Create { ppid: u32, pid: u32 },
    Destroy { ppid: u32, pid: u32 },
    CreateName { ppid: u32, pid: u32, name: String },
    DestroyName { ppid: u32, pid: u32, name: String },
    ThreadName { pid: u32, tid: u32, name: String },
    Unknown(Vec<u32>),
}

/// Payload of a `TraceEvent()` user event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserData {
    /// `_NTO_TRACE_INSERTSUSEREVENT` / `trace_logi()`.
    Pair(u32, u32),
    /// `_NTO_TRACE_INSERTUSRSTREVENT` / `trace_logf()`.
    Text(String),
    /// `_NTO_TRACE_INSERTCUSEREVENT` / `trace_logb()`.
    Words(Vec<u32>),
}
