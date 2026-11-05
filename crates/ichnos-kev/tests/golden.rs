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

//! Compares the reader with QNX `traceprinter` output for the same capture
//! (fixtures/boot.traceprinter.txt, generated from fixtures/boot.kev).

use ichnos_kev::{Event, EventKind, KevReader, Phase, SortedReader};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;

const KEV: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/boot.kev");
const PRINTED: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/boot.traceprinter.txt"
);

/// One `traceprinter` event record; `fields` include continuation lines.
#[derive(Debug)]
struct Printed {
    lsb: u32,
    cpu: u8,
    label: String,
    name: String,
    fields: Vec<String>,
}

fn printed() -> (Vec<(String, String)>, Vec<Printed>) {
    let text = std::fs::read_to_string(PRINTED).unwrap();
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

fn sorted_events() -> Vec<Event> {
    SortedReader::from_path(KEV)
        .unwrap()
        .map(|e| e.unwrap())
        .collect()
}

/// `traceprinter` abbreviates some kernel call names; the number is reliable.
fn event_key(label: &str, name: &str) -> String {
    match name.split_once('/') {
        Some((_, number)) if label.starts_with("KER_") => format!("{label}/{number}"),
        _ => format!("{label}:{name}"),
    }
}

fn our_fields(event: &Event) -> Vec<String> {
    let line = event.to_string();
    line.split_whitespace().skip(4).map(String::from).collect()
}

#[test]
fn header_fields_match() {
    let (expected, _) = printed();
    let reader = SortedReader::from_path(KEV).unwrap();
    let header = reader.header();
    for (key, value) in &expected {
        assert_eq!(header.get(key), Some(value.as_str()), "field {key}");
    }
    assert_eq!(header.cycles_per_sec, 62_500_000);
    assert_eq!(header.cpu_num, 2);
    assert_eq!(header.machine(), Some("QEMU_virt"));
    assert_eq!(reader.syspage().len(), 2832);
}

#[test]
fn counts_per_class_and_event_match() {
    let (_, expected) = printed();
    let events = sorted_events();
    assert_eq!(events.len(), expected.len());
    assert_eq!(events.len(), 44_430);

    let mut want_class = BTreeMap::new();
    let mut want_event = BTreeMap::new();
    for p in &expected {
        *want_class.entry(p.label.clone()).or_insert(0) += 1;
        *want_event.entry(event_key(&p.label, &p.name)).or_insert(0) += 1;
    }
    let mut got_class = BTreeMap::new();
    let mut got_event = BTreeMap::new();
    for e in &events {
        *got_class.entry(e.label().to_owned()).or_insert(0) += 1;
        *got_event
            .entry(event_key(e.label(), &e.name()))
            .or_insert(0) += 1;
    }
    assert_eq!(got_class, want_class);
    assert_eq!(got_event, want_event);
}

#[test]
fn event_order_and_identity_match() {
    let (_, expected) = printed();
    for (i, (e, p)) in sorted_events().iter().zip(&expected).enumerate() {
        let got = (e.time.lsb(), e.cpu, event_key(e.label(), &e.name()));
        let want = (p.lsb, p.cpu, event_key(&p.label, &p.name));
        assert_eq!(got, want, "event {i}");
    }
}

#[test]
fn thread_process_and_interrupt_payloads_match() {
    let (_, expected) = printed();
    let mut checked = 0;
    for (e, p) in sorted_events().iter().zip(&expected) {
        if matches!(
            e.kind,
            EventKind::Thread(_) | EventKind::Process(_) | EventKind::Interrupt(_)
        ) {
            assert_eq!(our_fields(e), p.fields, "{e}");
            checked += 1;
        }
    }
    assert_eq!(checked, 18_870 + 129 + 278);
}

#[test]
fn kernel_call_payloads_match() {
    let (_, expected) = printed();
    let (mut rets, mut errnos, mut sync_objects) = (0, 0, 0);
    for (e, p) in sorted_events().iter().zip(&expected) {
        let EventKind::KernelCall(call) = &e.kind else {
            continue;
        };
        let first = p.fields.first().and_then(|f| f.split_once(':'));
        match (call.phase, first) {
            (Phase::Exit, Some((_, value))) => {
                assert_eq!(call.ret(), Some(parse_int(value)), "{e}");
                rets += 1;
                if let Some(errno) = p.fields.get(1).and_then(|f| f.strip_prefix("errno:")) {
                    assert_eq!(call.errno(), Some(errno.parse().unwrap()), "{e}");
                    errnos += 1;
                }
            }
            (Phase::Enter, Some(("sync_p", value))) => {
                let sync_p = u64::from(call.args[1]) << 32 | u64::from(call.args[0]);
                assert_eq!(format!("0x{sync_p:016x}"), value, "{e}");
                sync_objects += 1;
            }
            _ => {}
        }
    }
    assert!(rets > 6000, "{rets} exit values compared");
    assert_eq!(errnos, 211);
    assert!(sync_objects > 100, "{sync_objects} sync objects compared");
}

fn parse_int(value: &str) -> i32 {
    let value = value.trim_end_matches(',');
    match value.strip_prefix("0x") {
        Some(hex) => u32::from_str_radix(hex, 16).unwrap() as i32,
        // Some calls print an unsigned decimal; the word is the same either way.
        None => value.parse::<i64>().unwrap() as u32 as i32,
    }
}

#[test]
fn timestamps_are_monotonic_and_converted() {
    let events = sorted_events();
    for pair in events.windows(2) {
        assert!(pair[0].time <= pair[1].time, "{} then {}", pair[0], pair[1]);
    }
    let first = events[0].time;
    assert_eq!(first.cycles, 0x06cb_38f7);
    assert_eq!(first.ns, first.cycles * 1_000_000_000 / 62_500_000);
}

#[test]
fn file_order_reader_yields_same_events_per_cpu() {
    let file = BufReader::new(File::open(KEV).unwrap());
    let file_order: Vec<Event> = KevReader::new(file).unwrap().map(|e| e.unwrap()).collect();
    let sorted = sorted_events();
    assert_eq!(file_order.len(), sorted.len());
    for cpu in 0..2 {
        let a = file_order.iter().filter(|e| e.cpu == cpu);
        let b = sorted.iter().filter(|e| e.cpu == cpu);
        assert!(a.eq(b), "CPU {cpu} differs");
    }
}
