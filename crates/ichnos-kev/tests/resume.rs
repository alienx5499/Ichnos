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

//! A sorted read resumed at a saved checkpoint yields exactly the events a
//! full read yields after that point.

mod common;

use common::fixture;
use ichnos_kev::{Event, SortedReader};
use std::io::Cursor;

/// Saves a checkpoint after every `step`-th event of `bytes` and checks a
/// read resumed there yields the rest of a full read; returns the count.
fn check(bytes: &[u8], step: usize) -> usize {
    let open = || Ok(Cursor::new(bytes));
    let all: Vec<Event> = SortedReader::open(open)
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut reader = SortedReader::open(open).unwrap();
    let mut saved = Vec::new();
    for i in 0..all.len() {
        reader.next().unwrap().unwrap();
        if i % step == 0 {
            saved.extend(reader.checkpoint().map(|c| (i + 1, c)));
        }
    }
    for (next, checkpoint) in &saved {
        let resumed = SortedReader::resume(open, checkpoint).unwrap();
        let rest: Vec<Event> = resumed.map(Result::unwrap).collect();
        assert!(rest == all[*next..], "resumed at event {next}");
    }
    saved.len()
}

#[test]
fn resumed_captures_continue_where_they_were_saved() {
    for name in ["boot.kev", "inversion-bad.kev", "inversion-ipc-bad.kev"] {
        let bytes = std::fs::read(fixture(name)).unwrap();
        let events = SortedReader::open(|| Ok(Cursor::new(&bytes[..])))
            .unwrap()
            .count();
        let saved = check(&bytes, 997);
        assert!(saved * 997 * 2 > events, "{name}: {saved} checkpoints");
    }
}

fn slot(cpu: u32, class: u32, code: u32, lsb: u32, data: [u32; 2]) -> Vec<u8> {
    let header = cpu << 24 | class << 10 | code;
    [header, lsb, data[0], data[1]]
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .collect()
}

#[test]
fn resuming_keeps_the_clock_and_a_buffer_slot_stamped_with_another_cpu() {
    let header =
        "TRACE_LITTLE_ENDIAN::TRUETRACE_CYCLES_PER_SEC::1000TRACE_CPU_NUM::2TRACE_SYSPAGE_LEN::0";
    let mut bytes = format!("TRACE_HEADER_BEGIN::{header}TRACE_HEADER_END::").into_bytes();
    // CPU 1's buffer (TIME high word 1, BUFFER of 5) holds a slot stamped CPU 0
    for s in [
        slot(0, 1, 1, 5, [1, 5]),
        slot(1, 1, 1, 10, [1, 10]),
        slot(1, 1, 2, 10, [1, 5]),
        slot(0, 4, 1, 12, [7, 1]),
        slot(1, 4, 1, 13, [8, 1]),
        slot(1, 1, 4, 14, [0, 0]),
        slot(0, 4, 1, 20, [7, 1]),
    ] {
        bytes.extend(s);
    }
    // two points fall where a cursor has read ahead into a buffer's framing
    assert_eq!(check(&bytes, 1), 5);
}
