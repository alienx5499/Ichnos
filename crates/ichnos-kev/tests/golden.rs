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

mod common;

use common::{assert_same_events, fixture, our_fields, parse_int, printed, Printed};
use ichnos_kev::{Event, EventKind, KevReader, Phase, SortedReader};
use std::fs::File;
use std::io::BufReader;

fn kev() -> String {
    fixture("boot.kev")
}

fn expected() -> (Vec<(String, String)>, Vec<Printed>) {
    printed(&fixture("boot.traceprinter.txt"))
}

fn sorted_events() -> Vec<Event> {
    common::sorted_events(&kev())
}

#[test]
fn header_fields_match() {
    let (expected, _) = expected();
    let reader = SortedReader::from_path(kev()).unwrap();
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
fn counts_order_and_identity_match() {
    let (_, expected) = expected();
    assert_eq!(assert_same_events(&sorted_events(), &expected), 44_430);
}

#[test]
fn thread_process_and_interrupt_payloads_match() {
    let (_, expected) = expected();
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
    let (_, expected) = expected();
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
    let file = BufReader::new(File::open(kev()).unwrap());
    let file_order: Vec<Event> = KevReader::new(file).unwrap().map(|e| e.unwrap()).collect();
    let sorted = sorted_events();
    assert_eq!(file_order.len(), sorted.len());
    for cpu in 0..2 {
        let a = file_order.iter().filter(|e| e.cpu == cpu);
        let b = sorted.iter().filter(|e| e.cpu == cpu);
        assert!(a.eq(b), "CPU {cpu} differs");
    }
}
