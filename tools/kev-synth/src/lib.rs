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

use ichnos_kev::{KevReader, SortedReader};
use std::fs;
use std::io::{self, Write};
use std::path::Path;

const SLOT_LEN: usize = 16;
const HEADER_END: &[u8] = b"TRACE_HEADER_END::";
const CONTROL_CLASS: u32 = 1;
const TIME: u32 = 1;
const BUFFER: u32 = 2;
const MAX_CPUS: usize = 64;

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

fn word(slot: &[u8; SLOT_LEN], i: usize) -> u32 {
    u32::from_le_bytes([slot[i], slot[i + 1], slot[i + 2], slot[i + 3]])
}

fn bad(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

fn is_control(header: u32, code: u32) -> bool {
    (header >> 10) & 0x1f == CONTROL_CLASS && header & 0x3ff == code
}

impl Source {
    /// Loads the trace (shortcut: whole source in memory, fine for MB-sized captures).
    pub fn load(path: &Path) -> io::Result<Self> {
        let bytes = fs::read(path)?;
        let reader = KevReader::new(bytes.as_slice()).map_err(io::Error::other)?;
        let syspage_len = reader.header().syspage_len as usize;
        let text_len = bytes
            .windows(HEADER_END.len())
            .position(|w| w == HEADER_END)
            .ok_or_else(|| bad("no TRACE_HEADER_END"))?
            + HEADER_END.len();
        let start = text_len + syspage_len;
        let body = &bytes[start..];
        if body.is_empty() || body.len() % SLOT_LEN != 0 {
            return Err(bad("event region is empty or not whole 16-byte slots"));
        }
        let slots: Vec<[u8; SLOT_LEN]> = body
            .chunks_exact(SLOT_LEN)
            .map(|c| c.try_into().expect("chunks_exact yields 16 bytes"))
            .collect();
        let (times, seq_step) = widen(&slots);
        let (first, last) = (times.iter().min(), times.iter().max());
        let shift = last.zip(first).map_or(1, |(l, f)| l - f + 1);
        let events = count(SortedReader::from_path(path).map_err(io::Error::other)?)?.0;
        Ok(Self {
            prefix: bytes[..start].to_vec(),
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

    fn shifted(&self, slot: &[u8; SLOT_LEN], time: u64, k: u64) -> [u8; SLOT_LEN] {
        let mut out = *slot;
        let header = word(slot, 0);
        let cpu = ((header >> 24) & 0x3f) as usize;
        let t = time + k * self.shift;
        out[4..8].copy_from_slice(&(t as u32).to_le_bytes());
        let simple = header >> 30 == 0;
        if simple && is_control(header, TIME) {
            out[8..12].copy_from_slice(&((t >> 32) as u32).to_le_bytes());
            out[12..16].copy_from_slice(&(t as u32).to_le_bytes());
        } else if is_control(header, BUFFER) {
            let step = self.seq_step[cpu].wrapping_mul(k as u32);
            let seq = word(slot, 8).wrapping_add(step);
            out[8..12].copy_from_slice(&seq.to_le_bytes());
        }
        out
    }
}

/// Widens slot timestamps to 64 bits per CPU exactly like the kev reader:
/// a simple TIME event sets the high word, a large backwards LSB step wraps it.
fn widen(slots: &[[u8; SLOT_LEN]]) -> (Vec<u64>, [u32; MAX_CPUS]) {
    let mut msb = [0u32; MAX_CPUS];
    let mut last: [Option<u32>; MAX_CPUS] = [None; MAX_CPUS];
    let mut seq_step = [0u32; MAX_CPUS];
    let times = slots
        .iter()
        .map(|slot| {
            let (header, lsb) = (word(slot, 0), word(slot, 4));
            let cpu = ((header >> 24) & 0x3f) as usize;
            if header >> 30 == 0 && is_control(header, TIME) {
                msb[cpu] = word(slot, 8);
            } else if last[cpu].is_some_and(|l| l > lsb && l - lsb > 1 << 31) {
                msb[cpu] = msb[cpu].wrapping_add(1);
            }
            if is_control(header, BUFFER) {
                seq_step[cpu] = seq_step[cpu].max(word(slot, 8));
            }
            last[cpu] = Some(lsb);
            (u64::from(msb[cpu]) << 32) | u64::from(lsb)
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
