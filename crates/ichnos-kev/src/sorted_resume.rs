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

//! Saving where a sorted read stands and going on from there on new
//! handles, so a viewer can jump into a big trace without reading it from
//! the start.

use super::{stream, SortedReader};
use crate::assemble::{Assembler, Clock};
use crate::error::Result;
use crate::event::Event;
use crate::header::read_header;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::io::{self, BufReader, Read, Seek};

/// Where a [`SortedReader`] stands between two events: per CPU the file
/// offset, the buffer framing and the clock, plus the events already read
/// ahead. Holds no file handle; only valid for the file it came from.
#[derive(Debug, Clone)]
pub struct Checkpoint {
    cursors: Vec<Cursor>,
    heads: Vec<Option<Event>>,
    pending: Vec<usize>,
    order: Option<BinaryHeap<Reverse<(u64, usize)>>>,
}

#[derive(Debug, Clone, Copy)]
struct Cursor {
    offset: u64,
    own_left: u32,
    clock: Clock,
    ended: bool,
}

impl<R: Read + Seek> SortedReader<R> {
    /// Where the read stands, or `None` while a CPU is inside an event (a
    /// combine event, a buffer's framing): ask again after the next event.
    pub fn checkpoint(&self) -> Option<Checkpoint> {
        let cursors = self.streams.iter().map(|s| {
            let clock = s.assembler.idle_clock()?;
            let cpu = &s.slots;
            cpu.peeked.is_none().then(|| Cursor {
                offset: cpu.slots.offset(),
                own_left: cpu.own_left,
                clock,
                ended: s.ended,
            })
        });
        Some(Checkpoint {
            cursors: cursors.collect::<Option<_>>()?,
            heads: self.heads.clone(),
            pending: self.pending.iter().copied().collect(),
            order: self.order.clone(),
        })
    }

    /// Reads on from `at`, a checkpoint of the same file. `open` is called
    /// once for the header and once per CPU, as in [`SortedReader::open`].
    pub fn resume(mut open: impl FnMut() -> io::Result<R>, at: &Checkpoint) -> Result<Self> {
        let (header, syspage, _) = read_header(&mut BufReader::new(open()?))?;
        if at.cursors.len() != usize::from(header.cpu_num) {
            let msg = "checkpoint is from a trace with another CPU count";
            return Err(io::Error::new(io::ErrorKind::InvalidInput, msg).into());
        }
        let mut streams = Vec::with_capacity(at.cursors.len());
        for (cpu, c) in (0..header.cpu_num).zip(&at.cursors) {
            let assembler = Assembler::one_clock_from(c.clock);
            let mut pipeline = stream(&mut open, &header, cpu, c.offset, assembler)?;
            pipeline.slots.own_left = c.own_left;
            pipeline.ended = c.ended;
            streams.push(pipeline);
        }
        Ok(Self {
            header,
            syspage,
            streams,
            heads: at.heads.clone(),
            pending: at.pending.iter().copied().collect(),
            order: at.order.clone(),
        })
    }
}
