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

//! One-line text rendering in the style of QNX `traceprinter`, for diffing.

use crate::event::{Class, Control, Event, EventKind, Interrupt, ProcessEvent, UserData};
use crate::kercall::Phase;
use std::fmt::{self, Write};

/// `_NTO_TRACE_KERCALL64`, also used by system events with 64-bit layouts.
const FLAG_64: u16 = 1 << 9;

impl Event {
    /// The `traceprinter` class column, e.g. `THREAD` or `KER_EXIT`.
    pub fn label(&self) -> &'static str {
        match (&self.class, &self.kind) {
            (_, EventKind::Thread(_)) => "THREAD",
            (_, EventKind::Process(_)) => "PROCESS",
            (_, EventKind::KernelCall(call)) => match call.phase {
                Phase::Enter => "KER_CALL",
                Phase::Exit => "KER_EXIT",
                Phase::Interrupted => "INT_CALL",
            },
            (Class::Empty, _) => "EMPTY",
            (Class::Control, _) => "CONTROL",
            (Class::KernelCall, _) => "KER_UNKNOWN",
            (Class::Interrupt, _) => "INTERRUPT",
            (Class::ProcessThread, _) => "PROCESS",
            (Class::System, _) => "SYSTEM",
            (Class::User, _) => "USREVENT",
            (Class::Comm, _) => "COMM",
            (Class::Quip, _) => "QUIP",
            (Class::Security, _) => "SEC",
            (Class::Qvm, _) => "QVM",
            (Class::Pmu, _) => "PMU",
            (Class::Unknown(_), _) => "UNKNOWN",
        }
    }

    /// The `traceprinter` event column, e.g. `THRUNNING` or `MSG_SENDV/11`.
    pub fn name(&self) -> String {
        match &self.kind {
            EventKind::Thread(t) => format!("TH{}", t.state.name()),
            EventKind::KernelCall(call) => {
                format!("{}/{:02}", call.name().unwrap_or("UNKNOWN"), call.number)
            }
            EventKind::Control(c) => match c {
                Control::Time { .. } => "TIME".into(),
                Control::Buffer { .. } => "BUFFER".into(),
                Control::BufferEnd => "BUFFER_END".into(),
                Control::Dropped { .. } => "DROPPED".into(),
                Control::Unknown(_) => self.numbered(),
            },
            EventKind::Interrupt(Interrupt::Deliver { .. }) => "INT_DELIVER".into(),
            EventKind::Process(p) => match p {
                ProcessEvent::Create { .. } => "PROCCREATE".into(),
                ProcessEvent::Destroy { .. } => "PROCDESTROY".into(),
                ProcessEvent::CreateName { .. } => "PROCCREATE_NAME".into(),
                ProcessEvent::DestroyName { .. } => "PROCDESTROY_NAME".into(),
                ProcessEvent::ThreadName { .. } => "PROCTHREAD_NAME".into(),
                ProcessEvent::Unknown(_) => self.numbered(),
            },
            _ => self
                .table_name()
                .map_or_else(|| self.numbered(), String::from),
        }
    }

    fn numbered(&self) -> String {
        format!("EVENT:{}", self.code)
    }

    fn table_name(&self) -> Option<String> {
        let (table, index) = match self.class {
            Class::System => (SYSTEM_NAMES, self.code & !FLAG_64),
            Class::Comm => (COMM_NAMES, self.code),
            _ => return None,
        };
        let name = table.get(usize::from(index)).filter(|n| !n.is_empty())?;
        let suffix = if self.class == Class::System && self.code & FLAG_64 != 0 {
            "_64"
        } else {
            ""
        };
        Some(format!("{name}{suffix}"))
    }

    /// The payload column.
    fn write_details(&self, w: &mut impl Write) -> fmt::Result {
        match &self.kind {
            EventKind::Thread(t) => {
                write!(w, "pid:{} tid:{}", t.pid, t.tid)?;
                match t.sched {
                    Some(s) => write!(w, " priority:{} policy:{}", s.priority, s.policy),
                    None => Ok(()),
                }
            }
            EventKind::Process(p) => match p {
                ProcessEvent::Create { ppid, pid } | ProcessEvent::Destroy { ppid, pid } => {
                    write!(w, "ppid:{ppid} pid:{pid}")
                }
                ProcessEvent::CreateName { ppid, pid, name }
                | ProcessEvent::DestroyName { ppid, pid, name } => {
                    write!(w, "ppid:{ppid} pid:{pid} name:{name}")
                }
                ProcessEvent::ThreadName { pid, tid, name } => {
                    write!(w, "pid:{pid} tid:{tid} name:{name}")
                }
                ProcessEvent::Unknown(words) => hex_words(w, words),
            },
            EventKind::Control(c) => match c {
                Control::Time { msb, lsb } => write!(w, "msb:0x{msb:08x} lsb(offset):0x{lsb:08x}"),
                Control::Buffer {
                    sequence,
                    num_events,
                } => write!(w, "sequence = {sequence}, num_events = {num_events}"),
                Control::BufferEnd => Ok(()),
                Control::Dropped { count } => write!(w, "dropped:{count}"),
                Control::Unknown(words) => hex_words(w, words),
            },
            EventKind::Interrupt(Interrupt::Deliver { intr_id }) => {
                write!(w, "intr_id:0x{intr_id:x}({intr_id})")
            }
            EventKind::Interrupt(Interrupt::Unknown(words)) => hex_words(w, words),
            EventKind::KernelCall(call) => match (call.ret(), call.errno()) {
                (Some(ret), Some(errno)) => write!(w, "ret_val:{ret}, errno:{errno}"),
                (Some(ret), None) => {
                    write!(w, "ret_val:{ret} ")?;
                    hex_words(w, call.args.get(1..).unwrap_or_default())
                }
                _ => hex_words(w, &call.args),
            },
            EventKind::User(UserData::Pair(d0, d1)) => write!(w, "d0:0x{d0:08x} d1:0x{d1:08x}"),
            EventKind::User(UserData::Text(text)) => write!(w, "STR:\"{text}\""),
            EventKind::User(UserData::Words(words)) | EventKind::Other(words) => {
                hex_words(w, words)
            }
        }
    }
}

fn hex_words(w: &mut impl Write, words: &[u32]) -> fmt::Result {
    for (i, word) in words.iter().enumerate() {
        let sep = if i == 0 { "" } else { " " };
        write!(w, "{sep}0x{word:08x}")?;
    }
    Ok(())
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "t:0x{:08x} CPU:{:02} {:<16}:{:<18} ",
            self.time.lsb(),
            self.cpu,
            self.label(),
            self.name(),
        )?;
        self.write_details(f)
    }
}

/// `_NTO_TRACE_SYS_*` by number; spelled the way `traceprinter` prints them.
const SYSTEM_NAMES: &[&str] = &[
    "",
    "RESERVED",
    "PATHMGR_OPEN",
    "APS_NAME",
    "APS_BUDGETS",
    "APS_BNKR",
    "MMAP",
    "MUNMAP",
    "MAPNAME",
    "ADDRESS",
    "FUNC_ENTER",
    "FUNC_EXIT",
    "SLOG2",
    "DEFRAG_START",
    "RUNSTATE",
    "POWER",
    "IPI",
    "PAGEWAIT",
    "TIMER",
    "DEFRAG_END",
    "PROFILE",
    "MAPNAME_64",
    "APS_PSTATS",
    "APS_OSTATS",
    "APS_INFO",
    "APS_JOIN",
    "APS_THREAD",
    "APS_PROCESS",
    "SCHED_CONF",
    "IST_ATTACH",
    "IST_DETACH",
    "PCTRACE",
    "SEND_IPI",
];

/// `_NTO_TRACE_COMM_*` by number.
const COMM_NAMES: &[&str] = &[
    "SND_MESSAGE",
    "SND_PULSE",
    "REC_MESSAGE",
    "REC_PULSE",
    "SND_PULSE_EXE",
    "SND_PULSE_DIS",
    "SND_PULSE_DEA",
    "SND_PULSE_UN",
    "SND_PULSE_QUN",
    "SIGNAL",
    "REPLY_MESSAGE",
    "MSG_ERROR",
];
