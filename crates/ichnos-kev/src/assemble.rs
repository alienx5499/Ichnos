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

//! Turns slots into whole events: joins combine slots and widens timestamps
//! to 64 bits. Pure state machine, no I/O.

use crate::error::{KevError, Result};
use crate::event::CONTROL_TIME;
use crate::header::MAX_CPUS;
use crate::slot::{Part, Slot};
use std::collections::VecDeque;

/// Payload cap per combine event; the docs say real ones stay within a few KiB.
pub const MAX_COMBINE_BYTES: usize = 64 * 1024;
/// Combine slots may be interlaced with other events, even a whole buffer of
/// another CPU at a buffer boundary, so finished events wait behind open ones.
const MAX_QUEUED: usize = 4096;
const MAX_OPEN: usize = 64;

/// A whole event before class-specific decoding.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawEvent {
    pub cpu: u8,
    pub class: u8,
    pub code: u16,
    pub injected: bool,
    /// True if the event spanned several slots (wide mode or a long payload).
    pub combine: bool,
    /// Full 64-bit clock value.
    pub cycles: u64,
    pub words: Vec<u32>,
    /// Byte offset of the first slot.
    pub offset: u64,
}

enum Entry {
    Done(RawEvent),
    Failed(KevError),
    Open {
        identity: u32,
        lsb: u32,
        event: RawEvent,
        too_large: bool,
    },
}

/// One CPU's clock: widens 32-bit slot timestamps to 64 bits. A simple TIME
/// event sets the high word; a large backwards step of the low word wraps it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Clock {
    msb: u32,
    last_lsb: Option<u32>,
}

impl Clock {
    /// The full timestamp of `slot`, the next slot stamped with this clock.
    pub fn timestamp(&mut self, slot: &Slot) -> u64 {
        if slot.is_control(CONTROL_TIME) && slot.part() == Part::Simple {
            self.msb = slot.data[0];
        } else if self
            .last_lsb
            .is_some_and(|last| last > slot.lsb && last - slot.lsb > 1 << 31)
        {
            // The LSB wrapped without a TIME event in between (e.g. it was dropped).
            self.msb = self.msb.wrapping_add(1);
        }
        self.last_lsb = Some(slot.lsb);
        (u64::from(self.msb) << 32) | u64::from(slot.lsb)
    }
}

pub struct Assembler {
    clocks: [Clock; MAX_CPUS as usize],
    queue: VecDeque<Entry>,
    open: usize,
    one_clock: bool,
}

impl Default for Assembler {
    fn default() -> Self {
        Self {
            clocks: [Clock::default(); MAX_CPUS as usize],
            queue: VecDeque::new(),
            open: 0,
            one_clock: false,
        }
    }
}

impl Assembler {
    /// For one CPU's buffers: slots stamped with another CPU are widened with
    /// the buffer's clock, since the stamped CPU's TIME events are not seen.
    pub fn one_clock() -> Self {
        Self {
            one_clock: true,
            ..Self::default()
        }
    }

    /// A one-clock assembler that goes on from `clock`.
    pub(crate) fn one_clock_from(clock: Clock) -> Self {
        let mut assembler = Self::one_clock();
        assembler.clocks[0] = clock;
        assembler
    }

    /// The clock of a one-clock assembler holding no event, the whole state
    /// it needs to go on; `None` while an event is still queued.
    pub(crate) fn idle_clock(&self) -> Option<Clock> {
        (self.one_clock && self.queue.is_empty()).then_some(self.clocks[0])
    }

    pub fn push(&mut self, slot: Slot) {
        match slot.part() {
            Part::Simple => {
                let event = self.start(&slot);
                self.queue.push_back(Entry::Done(event));
            }
            Part::Begin => {
                if let Some(i) = self.find_open(&slot) {
                    self.fail(i);
                }
                let event = self.start(&slot);
                self.queue.push_back(Entry::Open {
                    identity: slot.identity(),
                    lsb: slot.lsb,
                    event,
                    too_large: false,
                });
                self.open += 1;
            }
            Part::Continue | Part::End => self.extend(&slot),
        }
        self.enforce_limits();
    }

    /// The next finished event or error, in order of first slot.
    pub fn pop(&mut self) -> Option<Result<RawEvent>> {
        match self.queue.front()? {
            Entry::Open { .. } => None,
            _ => match self.queue.pop_front()? {
                Entry::Done(event) => Some(Ok(event)),
                Entry::Failed(err) => Some(Err(err)),
                Entry::Open { .. } => unreachable!("front checked above"),
            },
        }
    }

    /// Call at end of input: every still-open combine event becomes an error.
    pub fn finish(&mut self) {
        for i in 0..self.queue.len() {
            if matches!(self.queue[i], Entry::Open { .. }) {
                self.fail(i);
            }
        }
    }

    fn start(&mut self, slot: &Slot) -> RawEvent {
        let combine = slot.part() != Part::Simple;
        // Most combine events are a wide-mode pair: room for both slots up front.
        let mut words = Vec::with_capacity(if combine { 4 } else { 2 });
        words.extend_from_slice(&slot.data);
        RawEvent {
            cpu: slot.cpu(),
            class: slot.class(),
            code: slot.code(),
            injected: slot.injected(),
            combine,
            cycles: self.timestamp(slot),
            words,
            offset: slot.offset,
        }
    }

    fn timestamp(&mut self, slot: &Slot) -> u64 {
        let cpu = if self.one_clock { 0 } else { slot.cpu() };
        self.clocks[usize::from(cpu)].timestamp(slot)
    }

    fn find_open(&self, slot: &Slot) -> Option<usize> {
        self.queue.iter().rposition(|e| {
            matches!(e, Entry::Open { identity, lsb, .. }
                if *identity == slot.identity() && *lsb == slot.lsb)
        })
    }

    fn extend(&mut self, slot: &Slot) {
        let Some(i) = self.find_open(slot) else {
            let err = KevError::OrphanContinuation {
                offset: slot.offset,
            };
            self.queue.push_back(Entry::Failed(err));
            return;
        };
        if let Entry::Open {
            event, too_large, ..
        } = &mut self.queue[i]
        {
            if event.words.len() * 4 + 8 > MAX_COMBINE_BYTES {
                *too_large = true;
                event.words = Vec::new();
            }
            if !*too_large {
                event.words.extend_from_slice(&slot.data);
            }
        }
        if slot.part() == Part::End {
            self.close(i);
        }
    }

    fn close(&mut self, i: usize) {
        if let Entry::Open {
            event, too_large, ..
        } = &mut self.queue[i]
        {
            let offset = event.offset;
            self.queue[i] = match too_large {
                false => Entry::Done(std::mem::take(event)),
                true => Entry::Failed(KevError::CombineTooLarge {
                    offset,
                    limit: MAX_COMBINE_BYTES,
                }),
            };
            self.open -= 1;
        }
    }

    fn fail(&mut self, i: usize) {
        if let Entry::Open { event, .. } = &self.queue[i] {
            let offset = event.offset;
            self.queue[i] = Entry::Failed(KevError::IncompleteCombine { offset });
            self.open -= 1;
        }
    }

    fn enforce_limits(&mut self) {
        while self.queue.len() > MAX_QUEUED || self.open > MAX_OPEN {
            let oldest_open = self
                .queue
                .iter()
                .position(|e| matches!(e, Entry::Open { .. }));
            match oldest_open {
                Some(i) => self.fail(i),
                None => break,
            }
        }
    }
}

#[cfg(test)]
#[path = "assemble_tests.rs"]
mod tests;
