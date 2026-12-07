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

//! Globally time-ordered reading. The kernel fills one buffer per CPU and
//! tracelogger writes whole buffers as they fill, so a quiet CPU's buffer can
//! cover far more time than the busy CPU buffers around it. Instead of holding
//! buffers in memory, each CPU gets its own cursor over the file and the
//! cursors are merged by timestamp.

use crate::assemble::Assembler;
use crate::error::{KevError, Result};
use crate::event::{Event, CONTROL_BUFFER, CONTROL_BUFFER_END, CONTROL_TIME};
use crate::header::{read_header, TraceHeader};
use crate::reader::Pipeline;
use crate::slot::{Slot, SlotReader, SLOT_LEN};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

#[path = "sorted_resume.rs"]
mod resume;
pub use resume::Checkpoint;

/// A kernel trace buffer is 16 KiB of 16-byte slots, minus its own header.
const MAX_BUFFER_EVENTS: u32 = 1024;
/// Holds a whole kernel buffer and more, so checking its framing seeks in memory.
const CURSOR_BUFFER: usize = 64 * 1024;
/// From this many CPUs a heap picks the earliest head faster than a scan
/// (22.1 vs 32.6 ns per event at 8; the scan wins at 2, 12.8 vs 16.2).
const HEAP_FROM_CPUS: usize = 8;

/// Streams events of all CPUs in timestamp order (ties go to the lower CPU).
///
/// Needs `Seek` plus a way to open the input again, one handle per CPU.
/// Memory stays constant whatever the file size.
pub struct SortedReader<R> {
    header: TraceHeader,
    syspage: Vec<u8>,
    streams: Vec<Pipeline<CpuSlots<R>>>,
    heads: Vec<Option<Event>>,
    /// The streams whose head is to be read next, in CPU order.
    pending: VecDeque<usize>,
    /// The heads' times and CPUs, earliest on top; used from `HEAP_FROM_CPUS`.
    order: Option<BinaryHeap<Reverse<(u64, usize)>>>,
}

impl SortedReader<File> {
    pub fn from_path(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        Self::open(|| File::open(path))
    }
}

impl<R: Read + Seek> SortedReader<R> {
    /// `open` is called once for the header and once per CPU.
    pub fn open(mut open: impl FnMut() -> io::Result<R>) -> Result<Self> {
        let (header, syspage, start) = read_header(&mut BufReader::new(open()?))?;
        let mut streams = Vec::with_capacity(usize::from(header.cpu_num));
        for cpu in 0..header.cpu_num {
            streams.push(stream(
                &mut open,
                &header,
                cpu,
                start,
                Assembler::one_clock(),
            )?);
        }
        let n = streams.len();
        Ok(Self {
            header,
            syspage,
            streams,
            heads: vec![None; n],
            pending: (0..n).collect(),
            order: (n >= HEAP_FROM_CPUS).then(|| BinaryHeap::with_capacity(n)),
        })
    }

    pub fn header(&self) -> &TraceHeader {
        &self.header
    }

    pub fn syspage(&self) -> &[u8] {
        &self.syspage
    }
}

impl<R: Read + Seek> Iterator for SortedReader<R> {
    type Item = Result<Event>;

    fn next(&mut self) -> Option<Self::Item> {
        // an error leaves its stream pending, to be read again next call
        while let Some(&i) = self.pending.front() {
            match self.streams[i].next() {
                Some(Ok(event)) => {
                    if let Some(order) = &mut self.order {
                        order.push(Reverse((event.time.cycles, i)));
                    }
                    self.heads[i] = Some(event);
                }
                Some(Err(err)) => return Some(Err(err)),
                None => {}
            }
            self.pending.pop_front();
        }
        let earliest = match &mut self.order {
            Some(order) => order.pop()?.0 .1,
            None => {
                let heads = self.heads.iter().enumerate();
                let times = heads.filter_map(|(i, head)| head.as_ref().map(|e| (e.time.cycles, i)));
                times.min()?.1
            }
        };
        self.pending.push_back(earliest);
        self.heads[earliest].take().map(Ok)
    }
}

/// CPU `cpu`'s events from byte `offset`, on a new handle from `open`.
fn stream<R: Read + Seek>(
    open: &mut impl FnMut() -> io::Result<R>,
    header: &TraceHeader,
    cpu: u8,
    offset: u64,
    assembler: Assembler,
) -> Result<Pipeline<CpuSlots<R>>> {
    let mut inner = open()?;
    inner.seek(SeekFrom::Start(offset))?;
    let slots = SlotReader::new(BufReader::with_capacity(CURSOR_BUFFER, inner), offset);
    let cursor = CpuSlots::new(slots, cpu, header.cpu_num);
    Ok(Pipeline::new(cursor, header.clone(), assembler))
}

/// The slots of one CPU's buffers. A well-framed buffer goes whole to the CPU
/// that owns it, even slots stamped with another CPU: the kernel sometimes
/// writes those, they are in time order only within their buffer, and
/// traceprinter shows them there. Other cursors skip the buffer. Slots outside
/// well-framed buffers go by their stamp. CPU 0's cursor also reports problems
/// that belong to no CPU (truncation, out-of-range CPU numbers) so they appear once.
struct CpuSlots<R> {
    slots: SlotReader<BufReader<R>>,
    cpu: u8,
    cpu_num: u8,
    /// The slot or error read after a TIME slot, still to be handled.
    peeked: Option<Result<Slot>>,
    /// Slots of our current buffer still to come.
    own_left: u32,
}

impl<R: Read + Seek> CpuSlots<R> {
    fn new(slots: SlotReader<BufReader<R>>, cpu: u8, cpu_num: u8) -> Self {
        Self {
            slots,
            cpu,
            cpu_num,
            peeked: None,
            own_left: 0,
        }
    }

    fn reports_shared(&self) -> bool {
        self.cpu == 0
    }

    /// I/O errors are per handle; format errors are reported by CPU 0 only.
    fn surface(&self, err: KevError) -> Option<Result<Slot>> {
        match err {
            KevError::Io(_) => Some(Err(err)),
            _ => self.reports_shared().then_some(Err(err)),
        }
    }

    /// Called after a TIME slot outside our buffers. A buffer starts TIME,
    /// BUFFER and ends BUFFER_END, all stamped with the owner. Every cursor
    /// checks the same framing, so each buffer has exactly one taker: a
    /// foreign one is skipped, our own is taken whole, a bad one slot by slot.
    fn enter_buffer(&mut self, time: &Slot) -> Result<()> {
        let next = match self.slots.next() {
            Some(Ok(slot)) => slot,
            other => {
                self.peeked = other;
                return Ok(());
            }
        };
        let num_events = next.data[1];
        let frames_buffer = next.is_control(CONTROL_BUFFER)
            && next.cpu() == time.cpu()
            && (3..=MAX_BUFFER_EVENTS).contains(&num_events);
        self.peeked = Some(Ok(next));
        if !frames_buffer {
            return Ok(());
        }
        let body = self.slots.offset();
        let to_last = i64::from(num_events - 3) * SLOT_LEN as i64;
        self.slots.seek_relative(to_last)?;
        let ends_buffer = match self.slots.next() {
            Some(Ok(last)) => last.is_control(CONTROL_BUFFER_END) && last.cpu() == time.cpu(),
            Some(Err(err @ KevError::Io(_))) => return Err(err),
            // Past the end, maybe mid-slot: rescan from the body to report it.
            _ => return Ok(self.slots.seek_to(body)?),
        };
        if ends_buffer && time.cpu() != self.cpu {
            self.peeked = None;
            return Ok(());
        }
        self.slots.seek_relative(-to_last - SLOT_LEN as i64)?;
        if ends_buffer {
            // BUFFER (peeked), the body and BUFFER_END.
            self.own_left = num_events - 1;
        }
        Ok(())
    }
}

impl<R: Read + Seek> Iterator for CpuSlots<R> {
    type Item = Result<Slot>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let slot = match self.peeked.take().or_else(|| self.slots.next())? {
                Ok(slot) => slot,
                Err(err) => return self.surface(err),
            };
            if self.own_left > 0 {
                self.own_left -= 1;
                return Some(Ok(slot));
            }
            let cpu = slot.cpu();
            if cpu < self.cpu_num && slot.is_control(CONTROL_TIME) {
                if let Err(err) = self.enter_buffer(&slot) {
                    return self.surface(err);
                }
            }
            if cpu == self.cpu || (cpu >= self.cpu_num && self.reports_shared()) {
                return Some(Ok(slot));
            }
        }
    }
}

#[cfg(test)]
#[path = "sorted_tests.rs"]
mod tests;
