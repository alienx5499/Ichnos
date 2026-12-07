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

use super::*;
use std::io::Cursor;

/// A file of user events on `cpus` CPUs, each CPU's times rising, with
/// ties across CPUs, written in an order that mixes the CPUs.
fn trace(cpus: u32) -> Vec<u8> {
    let fields = format!(
        "TRACE_LITTLE_ENDIAN::TRUETRACE_CYCLES_PER_SEC::1000TRACE_CPU_NUM::{cpus}TRACE_SYSPAGE_LEN::0"
    );
    let mut bytes = format!("TRACE_HEADER_BEGIN::{fields}TRACE_HEADER_END::").into_bytes();
    let mut times = vec![0u32; cpus as usize];
    let mut seed = 0x9e37_79b9u32;
    for n in 0..4000u32 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let cpu = seed % cpus;
        times[cpu as usize] += seed % 3;
        let header = cpu << 24 | 6 << 10;
        for word in [header, times[cpu as usize], n, 0] {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
    }
    bytes
}

fn read(bytes: &[u8], heap: bool) -> Vec<Event> {
    let mut reader = SortedReader::open(|| Ok(Cursor::new(bytes))).unwrap();
    let n = reader.streams.len();
    reader.order = heap.then(|| BinaryHeap::with_capacity(n));
    reader.map(|e| e.unwrap()).collect()
}

#[test]
fn heap_and_scan_give_the_same_order() {
    for cpus in [2, 3, 8, 12] {
        let bytes = trace(cpus);
        let scan = read(&bytes, false);
        assert_eq!(scan.len(), 4000);
        assert!(scan
            .windows(2)
            .all(|w| w[0].time.cycles <= w[1].time.cycles));
        assert_eq!(scan, read(&bytes, true), "{cpus} CPUs");
    }
}
