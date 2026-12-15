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

//! One 16-byte event buffer slot (`traceevent_t`) and its header bit fields.

use crate::error::{KevError, Result};
use crate::event::CONTROL_CLASS;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom};

pub const SLOT_LEN: usize = 16;

/// How a slot takes part in an event (`_TRACE_STRUCT_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Simple,
    Begin,
    Continue,
    End,
}

/// A raw slot: header word, timestamp LSB, two data words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub header: u32,
    pub lsb: u32,
    pub data: [u32; 2],
    /// Byte offset of the slot in the file, for error reports.
    pub offset: u64,
}

impl Slot {
    pub fn from_bytes(bytes: [u8; SLOT_LEN], offset: u64) -> Self {
        let word =
            |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
        Self {
            header: word(0),
            lsb: word(4),
            data: [word(8), word(12)],
            offset,
        }
    }

    pub fn part(&self) -> Part {
        match self.header >> 30 {
            0 => Part::Simple,
            1 => Part::Begin,
            2 => Part::Continue,
            _ => Part::End,
        }
    }

    pub fn cpu(&self) -> u8 {
        ((self.header >> 24) & 0x3f) as u8
    }

    /// Internal class number (`_TRACE_*_C >> 10`).
    pub fn class(&self) -> u8 {
        ((self.header >> 10) & 0x1f) as u8
    }

    pub fn code(&self) -> u16 {
        (self.header & 0x3ff) as u16
    }

    /// Whether this is the control event `code` (`CONTROL_*` in `event`).
    pub fn is_control(&self, code: u16) -> bool {
        self.class() == CONTROL_CLASS && self.code() == code
    }

    /// Set on events a process inserted itself (`_NTO_TRACE_PROCESS_INJECTED`).
    pub fn injected(&self) -> bool {
        self.header & 0x0001_0000 != 0
    }

    /// The header with the part bits cleared: all slots of one combine event share it.
    pub fn identity(&self) -> u32 {
        self.header & 0x3fff_ffff
    }
}

/// Reads slots one at a time from any reader; wrap files in a `BufReader`.
pub struct SlotReader<R> {
    inner: R,
    offset: u64,
    done: bool,
}

impl<R: Read> SlotReader<R> {
    pub fn new(inner: R, offset: u64) -> Self {
        Self {
            inner,
            offset,
            done: false,
        }
    }
}

impl<R: Read + Seek> SlotReader<BufReader<R>> {
    /// Jumps forward or back, keeping buffered data when the target is inside it.
    /// Only valid after whole slots: a short final read leaves the handle
    /// past `offset`, so use [`Self::seek_to`] then.
    pub fn seek_relative(&mut self, delta: i64) -> io::Result<()> {
        self.inner.seek_relative(delta)?;
        self.offset = self.offset.wrapping_add_signed(delta);
        self.done = false;
        Ok(())
    }

    /// Jumps to an absolute file offset.
    pub fn seek_to(&mut self, offset: u64) -> io::Result<()> {
        self.inner.seek(SeekFrom::Start(offset))?;
        self.offset = offset;
        self.done = false;
        Ok(())
    }

    /// File offset of the next slot.
    pub fn offset(&self) -> u64 {
        self.offset
    }
}

impl<R: BufRead> Iterator for SlotReader<R> {
    type Item = Result<Slot>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        // Fast path: decode straight from the buffer when a whole slot is there.
        // Errors and short buffers fall through to the copying loop, which reports them.
        if let Ok(buf) = self.inner.fill_buf() {
            if let Some(bytes) = buf.first_chunk::<SLOT_LEN>() {
                let slot = Slot::from_bytes(*bytes, self.offset);
                self.inner.consume(SLOT_LEN);
                self.offset += SLOT_LEN as u64;
                return Some(Ok(slot));
            }
        }
        let mut bytes = [0u8; SLOT_LEN];
        let mut filled = 0;
        while filled < SLOT_LEN {
            match self.inner.read(&mut bytes[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => {
                    self.done = true;
                    return Some(Err(e.into()));
                }
            }
        }
        if filled < SLOT_LEN {
            self.done = true;
            return (filled > 0).then_some(Err(KevError::Truncated {
                offset: self.offset,
                what: "event slot",
            }));
        }
        let slot = Slot::from_bytes(bytes, self.offset);
        self.offset += SLOT_LEN as u64;
        Some(Ok(slot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_header_bit_fields() {
        // CPU 1, combine begin, class 4 (process/thread), event 0xc0 (PROCCREATE_NAME).
        let slot = Slot {
            header: 0x4100_10c0,
            lsb: 0,
            data: [0, 0],
            offset: 0,
        };
        assert_eq!(slot.part(), Part::Begin);
        assert_eq!(slot.cpu(), 1);
        assert_eq!(slot.class(), 4);
        assert_eq!(slot.code(), 0xc0);
        assert_eq!(slot.identity(), 0x0100_10c0);
    }

    #[test]
    fn reports_partial_final_slot() {
        let bytes = [0u8; SLOT_LEN + 5];
        let mut reader = SlotReader::new(&bytes[..], 100);
        assert!(reader.next().unwrap().is_ok());
        let err = reader.next().unwrap().unwrap_err();
        assert!(matches!(err, KevError::Truncated { offset: 116, .. }));
        assert!(reader.next().is_none());
    }
}
