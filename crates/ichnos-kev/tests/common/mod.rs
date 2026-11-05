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

//! Parses committed `traceprinter` output so tests can compare the reader with it.
#![allow(dead_code)] // each test file uses a different subset

use ichnos_kev::{Event, SortedReader};
use std::collections::BTreeMap;

/// Path of a file under the repository's `fixtures/` directory.
pub fn fixture(name: &str) -> String {
    format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// One `traceprinter` event record; `fields` include continuation lines.
#[derive(Debug)]
pub struct Printed {
    pub lsb: u32,
    pub cpu: u8,
    pub label: String,
    pub name: String,
    pub fields: Vec<String>,
}

/// The header `TRACE_*` pairs and the event records of a `traceprinter` dump.
pub fn printed(path: &str) -> (Vec<(String, String)>, Vec<Printed>) {
    let text = std::fs::read_to_string(path).unwrap();
    let mut header = Vec::new();
    let mut records: Vec<Printed> = Vec::new();
    let mut in_events = false;
    for line in text.lines() {
        if line.starts_with(" -- KERNEL EVENTS") {
            in_events = true;
        } else if !in_events {
            if let Some((key, value)) = line.split_once(":: ") {
                if let Some(key) = key.trim().strip_prefix("TRACE_") {
                    header.push((key.to_owned(), value.to_owned()));
                }
            }
        } else if let Some(rest) = line.strip_prefix("t:0x") {
            let tokens: Vec<&str> = rest.split_whitespace().collect();
            records.push(Printed {
                lsb: u32::from_str_radix(tokens[0], 16).unwrap(),
                cpu: tokens[1].trim_start_matches("CPU:").parse().unwrap(),
                label: tokens[2].to_owned(),
                name: tokens[3].trim_start_matches(':').to_owned(),
                fields: tokens[4..].iter().map(|t| t.to_string()).collect(),
            });
        } else if line.starts_with(' ') {
            let last = records.last_mut().unwrap();
            last.fields
                .extend(line.split_whitespace().map(String::from));
        }
    }
    (header, records)
}

pub fn sorted_events(kev: &str) -> Vec<Event> {
    SortedReader::from_path(kev)
        .unwrap()
        .map(|e| e.unwrap())
        .collect()
}

/// `traceprinter` abbreviates some kernel call names; the number is reliable.
pub fn event_key(label: &str, name: &str) -> String {
    match name.split_once('/') {
        Some((_, number)) if label.starts_with("KER_") => format!("{label}/{number}"),
        _ => format!("{label}:{name}"),
    }
}

/// Our payload columns, split like `traceprinter`'s.
pub fn our_fields(event: &Event) -> Vec<String> {
    let line = event.to_string();
    line.split_whitespace().skip(4).map(String::from).collect()
}

/// Checks per-class and per-event counts, then that every event lines up
/// with `traceprinter`'s in time, CPU and identity. Returns the event count.
pub fn assert_same_events(events: &[Event], expected: &[Printed]) -> usize {
    assert_eq!(events.len(), expected.len());
    let mut want_class = BTreeMap::new();
    let mut want_event = BTreeMap::new();
    for p in expected {
        *want_class.entry(p.label.clone()).or_insert(0) += 1;
        *want_event.entry(event_key(&p.label, &p.name)).or_insert(0) += 1;
    }
    let mut got_class = BTreeMap::new();
    let mut got_event = BTreeMap::new();
    for e in events {
        *got_class.entry(e.label().to_owned()).or_insert(0) += 1;
        *got_event
            .entry(event_key(e.label(), &e.name()))
            .or_insert(0) += 1;
    }
    assert_eq!(got_class, want_class);
    assert_eq!(got_event, want_event);
    for (i, (e, p)) in events.iter().zip(expected).enumerate() {
        let got = (e.time.lsb(), e.cpu, event_key(e.label(), &e.name()));
        let want = (p.lsb, p.cpu, event_key(&p.label, &p.name));
        assert_eq!(got, want, "event {i}");
    }
    events.len()
}

/// A `traceprinter` integer field such as `ret_val:0` or `owner:-1`, as a word.
pub fn parse_int(value: &str) -> i32 {
    let value = value.trim_end_matches(',');
    match value.strip_prefix("0x") {
        Some(hex) => u32::from_str_radix(hex, 16).unwrap() as i32,
        // Some calls print an unsigned decimal; the word is the same either way.
        None => value.parse::<i64>().unwrap() as u32 as i32,
    }
}
