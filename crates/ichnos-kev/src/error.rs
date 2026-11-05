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

use std::io;

/// Everything that can go wrong while reading a `.kev` file.
///
/// Header errors are fatal. Event errors carry the byte offset of the
/// offending slot; the event iterators yield them and keep going.
#[derive(Debug, thiserror::Error)]
pub enum KevError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),

    #[error("not a .kev file: missing TRACE_HEADER_BEGIN")]
    NotKev,

    #[error("header has no TRACE_HEADER_END within {limit} bytes")]
    HeaderTooLong { limit: usize },

    #[error("header field TRACE_{0} is missing")]
    MissingField(&'static str),

    #[error("header field TRACE_{key} has an invalid value {value:?}")]
    BadField { key: &'static str, value: String },

    #[error("unsupported trace: {0}")]
    Unsupported(String),

    #[error("syspage of {len} bytes exceeds the {limit} byte limit")]
    SyspageTooLarge { len: u64, limit: u64 },

    #[error("file ends inside {what} at byte {offset}")]
    Truncated { offset: u64, what: &'static str },

    #[error("combine continuation at byte {offset} has no matching begin")]
    OrphanContinuation { offset: u64 },

    #[error("combine event begun at byte {offset} never ended")]
    IncompleteCombine { offset: u64 },

    #[error("combine event begun at byte {offset} exceeds {limit} bytes")]
    CombineTooLarge { offset: u64, limit: usize },

    #[error("event at byte {offset} names CPU {cpu}, but the trace has {cpu_num} CPUs")]
    CpuOutOfRange { offset: u64, cpu: u8, cpu_num: u8 },
}

pub type Result<T> = std::result::Result<T, KevError>;
