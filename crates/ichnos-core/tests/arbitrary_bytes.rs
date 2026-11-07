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

//! The fuzz targets' harness on stable: deterministic pseudo-random inputs
//! through both readers and the analyser must never panic or hang.
//! `fuzz/` runs the same harness under libFuzzer for open-ended search.

use ichnos_core::{Analyzer, Config, Scope};
use ichnos_kev::{KevReader, SortedReader};
use std::io::Cursor;

const KEV: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/inversion-bad.kev"
);

/// What `fuzz/fuzz_targets/kev_reader.rs` and `analyze.rs` do with one input.
fn harness(data: &[u8]) {
    if let Ok(reader) = KevReader::new(data) {
        reader.for_each(|e| drop(e.map(|e| e.to_string())));
    }
    let Ok(reader) = SortedReader::open(|| Ok(Cursor::new(data))) else {
        return;
    };
    let header = reader.header().clone();
    let mut analyzer = Analyzer::new(Config::new(Scope::All, 0));
    for event in reader.flatten() {
        let _ = event.to_string();
        analyzer.push(&event);
    }
    let _ = analyzer.finish(&header);
}

/// Deterministic xorshift so failures reproduce.
fn rng(mut state: u64) -> impl FnMut() -> u64 {
    move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    }
}

/// The fixture's header with its syspage dropped, then its first event slots.
fn small_trace() -> Vec<u8> {
    let bytes = std::fs::read(KEV).unwrap();
    let tag = b"TRACE_HEADER_END::";
    let end = bytes.windows(tag.len()).position(|w| w == tag).unwrap() + tag.len();
    let header = String::from_utf8(bytes[..end].to_vec()).unwrap();
    let mut out = header
        .replace("TRACE_SYSPAGE_LEN::2832", "TRACE_SYSPAGE_LEN::0")
        .into_bytes();
    assert_ne!(out.len(), end, "fixture syspage length changed");
    let events = end + 2832;
    out.extend_from_slice(&bytes[events..events + 16 * 256]);
    out
}

#[test]
fn random_bytes_never_panic() {
    let mut next = rng(0x5eed);
    for _ in 0..1000 {
        let len = (next() % 2048) as usize;
        let data: Vec<u8> = (0..len).map(|_| next() as u8).collect();
        harness(&data);
    }
}

#[test]
fn mutated_small_traces_never_panic() {
    let original = small_trace();
    harness(&original);
    let mut next = rng(0xdead_beef);
    let digits = b"0123456789-:";
    for case in 0..3000 {
        let mut bytes = original.clone();
        for _ in 0..1 + next() % 16 {
            let at = (next() as usize) % bytes.len();
            // Header bytes get digits and separators half the time, to reach field parsing.
            bytes[at] = match case % 2 {
                0 if at < 600 => digits[(next() as usize) % digits.len()],
                _ => next() as u8,
            };
        }
        bytes.truncate(bytes.len() - (next() as usize) % 512);
        harness(&bytes);
    }
}
