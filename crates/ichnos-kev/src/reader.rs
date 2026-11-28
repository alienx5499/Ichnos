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

//! File-order event reading over any `BufRead`.

use crate::assemble::Assembler;
use crate::decode::decode;
use crate::error::{KevError, Result};
use crate::event::Event;
use crate::header::{read_header, TraceHeader};
use crate::slot::{Slot, SlotReader};
use std::io::BufRead;

/// Slots in, typed events out. Shared by both readers.
pub(crate) struct Pipeline<S> {
    pub(crate) slots: S,
    pub(crate) assembler: Assembler,
    header: TraceHeader,
    pub(crate) ended: bool,
}

impl<S: Iterator<Item = Result<Slot>>> Pipeline<S> {
    pub(crate) fn new(slots: S, header: TraceHeader, assembler: Assembler) -> Self {
        Self {
            slots,
            assembler,
            header,
            ended: false,
        }
    }
}

impl<S: Iterator<Item = Result<Slot>>> Iterator for Pipeline<S> {
    type Item = Result<Event>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(ready) = self.assembler.pop() {
                return Some(ready.map(|raw| {
                    let ns = self.header.cycles_to_ns(raw.cycles);
                    decode(raw, ns)
                }));
            }
            if self.ended {
                return None;
            }
            match self.slots.next() {
                Some(Ok(slot)) if slot.cpu() >= self.header.cpu_num => {
                    return Some(Err(KevError::CpuOutOfRange {
                        offset: slot.offset,
                        cpu: slot.cpu(),
                        cpu_num: self.header.cpu_num,
                    }));
                }
                Some(Ok(slot)) => self.assembler.push(slot),
                Some(Err(err)) => return Some(Err(err)),
                None => {
                    self.ended = true;
                    self.assembler.finish();
                }
            }
        }
    }
}

/// Streams events in file order: per CPU in time order, but CPUs come in
/// buffer-sized batches. Use [`crate::SortedReader`] for one global time order.
///
/// Memory stays constant whatever the file size. Malformed slots yield an
/// `Err` and reading continues; I/O errors and truncation end the stream.
pub struct KevReader<R> {
    syspage: Vec<u8>,
    events: Pipeline<SlotReader<R>>,
}

impl<R: BufRead> KevReader<R> {
    /// Reads the header and syspage; events are read lazily by iterating.
    pub fn new(mut inner: R) -> Result<Self> {
        let (header, syspage, events_offset) = read_header(&mut inner)?;
        let slots = SlotReader::new(inner, events_offset);
        Ok(Self {
            syspage,
            events: Pipeline::new(slots, header, Assembler::default()),
        })
    }

    pub fn header(&self) -> &TraceHeader {
        &self.events.header
    }

    /// The raw system page (`struct syspage_entry`) copied from the target.
    pub fn syspage(&self) -> &[u8] {
        &self.syspage
    }
}

impl<R: BufRead> Iterator for KevReader<R> {
    type Item = Result<Event>;

    fn next(&mut self) -> Option<Self::Item> {
        self.events.next()
    }
}
