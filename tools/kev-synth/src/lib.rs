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

//! Builds a synthetic `.kev` by repeating a real trace's event stream with
//! timestamps shifted forward one trace span per repeat. The header and
//! syspage are copied once; each repeat rewrites only slot timestamps, the
//! TIME events' clock words and the per-CPU BUFFER sequence numbers.
#![forbid(unsafe_code)]

use ichnos_kev::{
    read_header, Clock, Part, Slot, SortedReader, CONTROL_BUFFER, CONTROL_TIME, SLOT_LEN,
};
use std::fs;
use std::io::{self, Write};
use std::path::Path;

const MAX_CPUS: usize = ichnos_kev::MAX_CPUS as usize;

/// A real trace held in memory, ready to be repeated.
pub struct Source {
    /// Header text plus syspage, copied verbatim.
    prefix: Vec<u8>,
    slots: Vec<[u8; SLOT_LEN]>,
    /// Full 64-bit clock value of each slot, widened the way the reader does.
    times: Vec<u64>,
    /// Cycles each repeat moves forward: last minus first timestamp, plus one.
    shift: u64,
    /// Highest BUFFER sequence number per CPU, added once per repeat.
    seq_step: [u32; MAX_CPUS],
    /// Events one copy of the trace yields through `SortedReader`.
    pub events: u64,
}

fn bad(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

fn slot(bytes: &[u8; SLOT_LEN]) -> Slot {
    Slot::from_bytes(*bytes, 0)
}

impl Source {
    /// Loads the trace (shortcut: whole source in memory, fine for MB-sized captures).
    pub fn load(path: &Path) -> io::Result<Self> {
        let bytes = fs::read(path)?;
        let (_, _, start) = read_header(&mut bytes.as_slice()).map_err(io::Error::other)?;
        let body = &bytes[start as usize..];
        if body.is_empty() || body.len() % SLOT_LEN != 0 {
            return Err(bad("event region is empty or not whole 16-byte slots"));
        }
        let slots: Vec<[u8; SLOT_LEN]> = body.as_chunks::<SLOT_LEN>().0.to_vec();
        let (times, seq_step) = widen(&slots);
        let (first, last) = (times.iter().min(), times.iter().max());
        let shift = last.zip(first).map_or(1, |(l, f)| l - f + 1);
        let events = count(SortedReader::from_path(path).map_err(io::Error::other)?)?.0;
        Ok(Self {
            prefix: bytes[..start as usize].to_vec(),
            slots,
            times,
            shift,
            seq_step,
            events,
        })
    }

    pub fn prefix_len(&self) -> u64 {
        self.prefix.len() as u64
    }

    pub fn body_len(&self) -> u64 {
        (self.slots.len() * SLOT_LEN) as u64
    }

    /// Repeats needed for an output of at least `size` bytes (minimum one).
    pub fn repeats_for(&self, size: u64) -> u64 {
        size.saturating_sub(self.prefix_len())
            .div_ceil(self.body_len())
            .max(1)
    }

    /// The last timestamp, in cycles, of a file with `repeats` copies.
    pub fn last_cycles(&self, repeats: u64) -> u64 {
        let last = self.times.iter().max().copied().unwrap_or(0);
        last + (repeats - 1) * self.shift
    }

    /// Writes the header once, then `repeats` shifted copies of the events.
    pub fn write(&self, repeats: u64, mut out: impl Write) -> io::Result<()> {
        out.write_all(&self.prefix)?;
        let mut chunk = Vec::with_capacity(self.slots.len() * SLOT_LEN);
        for k in 0..repeats {
            chunk.clear();
            for (slot, &time) in self.slots.iter().zip(&self.times) {
                chunk.extend_from_slice(&self.shifted(slot, time, k));
            }
            out.write_all(&chunk)?;
        }
        out.flush()
    }

    fn shifted(&self, bytes: &[u8; SLOT_LEN], time: u64, k: u64) -> [u8; SLOT_LEN] {
        let mut out = *bytes;
        let s = slot(bytes);
        let t = time + k * self.shift;
        out[4..8].copy_from_slice(&(t as u32).to_le_bytes());
        if s.part() == Part::Simple && s.is_control(CONTROL_TIME) {
            out[8..12].copy_from_slice(&((t >> 32) as u32).to_le_bytes());
            out[12..16].copy_from_slice(&(t as u32).to_le_bytes());
        } else if s.is_control(CONTROL_BUFFER) {
            let step = self.seq_step[usize::from(s.cpu())].wrapping_mul(k as u32);
            out[8..12].copy_from_slice(&s.data[0].wrapping_add(step).to_le_bytes());
        }
        out
    }
}

/// Widens slot timestamps to 64 bits per CPU with the reader's own clock.
fn widen(slots: &[[u8; SLOT_LEN]]) -> (Vec<u64>, [u32; MAX_CPUS]) {
    let mut clocks = [Clock::default(); MAX_CPUS];
    let mut seq_step = [0u32; MAX_CPUS];
    let times = slots
        .iter()
        .map(|bytes| {
            let s = slot(bytes);
            let cpu = usize::from(s.cpu());
            if s.is_control(CONTROL_BUFFER) {
                seq_step[cpu] = seq_step[cpu].max(s.data[0]);
            }
            clocks[cpu].timestamp(&s)
        })
        .collect();
    (times, seq_step)
}

/// Reads every event in time order, failing on any read error or on a CPU
/// whose timestamps go backwards. Returns the event count and last cycles.
pub fn count<R: io::Read + io::Seek>(reader: SortedReader<R>) -> io::Result<(u64, u64)> {
    let mut last = [0u64; MAX_CPUS];
    let mut events = 0u64;
    for event in reader {
        let event = event.map_err(io::Error::other)?;
        let cpu = usize::from(event.cpu);
        if event.time.cycles < last[cpu] {
            return Err(bad(format!(
                "cpu {cpu} time went backwards at event {events}"
            )));
        }
        last[cpu] = event.time.cycles;
        events += 1;
    }
    Ok((events, last.into_iter().max().unwrap_or(0)))
}

/// Parses `757K`, `64M` or `2G` (binary units) or a plain byte count.
pub fn parse_size(text: &str) -> Option<u64> {
    let (digits, unit) = match text.char_indices().last()? {
        (i, 'K' | 'k') => (&text[..i], 1 << 10),
        (i, 'M' | 'm') => (&text[..i], 1 << 20),
        (i, 'G' | 'g') => (&text[..i], 1 << 30),
        _ => (text, 1),
    };
    digits.parse::<u64>().ok()?.checked_mul(unit)
}
