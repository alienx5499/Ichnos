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

//! Streaming reader for QNX 8.0 `tracelogger` `.kev` files.
//!
//! A `.kev` file is a text header (`TRACE_KEY::value` pairs), a copy of the
//! target's system page, then 16-byte event slots written one kernel buffer
//! at a time. This crate reads them in constant memory, never panics on
//! malformed input, and needs no QNX libraries.
//!
//! ```no_run
//! use ichnos_kev::{EventKind, SortedReader};
//!
//! let reader = SortedReader::from_path("trace.kev")?;
//! println!("{} CPUs at {} Hz", reader.header().cpu_num, reader.header().cycles_per_sec);
//! for event in reader {
//!     if let EventKind::Thread(t) = event?.kind {
//!         println!("{}:{} -> {:?}", t.pid, t.tid, t.state);
//!     }
//! }
//! # Ok::<(), ichnos_kev::KevError>(())
//! ```
#![forbid(unsafe_code)]

mod assemble;
mod decode;
mod error;
mod event;
mod header;
mod kercall;
mod msg;
mod reader;
mod slot;
mod sorted;
mod sync;
mod text;
mod thread;

pub use assemble::Clock;
pub use error::{KevError, Result};
pub use event::{
    Class, Control, Event, EventKind, Interrupt, ProcessEvent, Sched, ThreadEvent, Timestamp,
    UserData, CONTROL_BUFFER, CONTROL_TIME,
};
pub use header::{read_header, TraceHeader, MAX_CPUS};
pub use kercall::{KernelCall, Phase};
pub use msg::MsgCall;
pub use reader::KevReader;
pub use slot::{Part, Slot, SLOT_LEN};
pub use sorted::{Checkpoint, SortedReader};
pub use sync::{MutexArgs, SyncCall};
pub use thread::ThreadState;
