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

//! Corrupt, truncated and hostile input must give errors, never panics,
//! hangs or unbounded memory.

use ichnos_kev::{EventKind, KevError, KevReader, Result, SortedReader, UserData};
use std::io::Cursor;

const KEV: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/boot.kev");

fn header_with(fields: &str) -> Vec<u8> {
    format!("TRACE_HEADER_BEGIN::{fields}TRACE_HEADER_END::").into_bytes()
}

fn header() -> Vec<u8> {
    header_with(
        "TRACE_LITTLE_ENDIAN::TRUETRACE_CYCLES_PER_SEC::1000TRACE_CPU_NUM::2TRACE_SYSPAGE_LEN::0",
    )
}

/// part: 0 simple, 1 begin, 2 continue, 3 end; class 4 is process/thread, 6 user, 1 control.
fn slot(part: u32, cpu: u32, class: u32, code: u32, lsb: u32, data: [u32; 2]) -> Vec<u8> {
    let header = part << 30 | cpu << 24 | class << 10 | code;
    [header, lsb, data[0], data[1]]
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .collect()
}

fn file(slots: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = header();
    slots.iter().for_each(|s| bytes.extend_from_slice(s));
    bytes
}

fn read_all(bytes: &[u8]) -> Result<Vec<Result<ichnos_kev::Event>>> {
    Ok(KevReader::new(bytes)?.collect())
}

fn read_sorted(bytes: &[u8]) -> Result<Vec<Result<ichnos_kev::Event>>> {
    Ok(SortedReader::open(|| Ok(Cursor::new(bytes)))?.collect())
}

fn header_error(bytes: &[u8]) -> KevError {
    KevReader::new(bytes)
        .err()
        .expect("header should be rejected")
}

#[test]
fn rejects_non_kev_input() {
    assert!(matches!(header_error(b""), KevError::NotKev));
    assert!(matches!(header_error(b"\x7fELF garbage"), KevError::NotKev));
    assert!(matches!(header_error(&[0u8; 100_000]), KevError::NotKev));
}

#[test]
fn rejects_unterminated_or_huge_header() {
    let open = b"TRACE_HEADER_BEGIN::TRACE_CPU_NUM::2";
    assert!(matches!(header_error(open), KevError::Truncated { .. }));
    let mut huge = b"TRACE_HEADER_BEGIN::".to_vec();
    huge.resize(200_000, b'A');
    assert!(matches!(
        header_error(&huge),
        KevError::HeaderTooLong { .. }
    ));
}

#[test]
fn rejects_bad_header_fields() {
    let cases = [
        ("TRACE_LITTLE_ENDIAN::TRUETRACE_CPU_NUM::2TRACE_SYSPAGE_LEN::0", "missing"),
        ("TRACE_LITTLE_ENDIAN::TRUETRACE_CYCLES_PER_SEC::0TRACE_CPU_NUM::2TRACE_SYSPAGE_LEN::0", "bad"),
        ("TRACE_LITTLE_ENDIAN::TRUETRACE_CYCLES_PER_SEC::9TRACE_CPU_NUM::0TRACE_SYSPAGE_LEN::0", "bad"),
        ("TRACE_LITTLE_ENDIAN::TRUETRACE_CYCLES_PER_SEC::9TRACE_CPU_NUM::65TRACE_SYSPAGE_LEN::0", "bad"),
        ("TRACE_LITTLE_ENDIAN::TRUETRACE_CYCLES_PER_SEC::99999999999999999999999TRACE_CPU_NUM::1TRACE_SYSPAGE_LEN::0", "bad"),
        ("TRACE_LITTLE_ENDIAN::TRUETRACE_CYCLES_PER_SEC::9TRACE_CPU_NUM::1TRACE_SYSPAGE_LEN::-4", "bad"),
        ("TRACE_LITTLE_ENDIAN::TRUETRACE_CYCLES_PER_SEC::9TRACE_CPU_NUM::1TRACE_SYSPAGE_LEN::4000000000", "syspage"),
        ("TRACE_BIG_ENDIAN::TRUETRACE_CYCLES_PER_SEC::9TRACE_CPU_NUM::1TRACE_SYSPAGE_LEN::0", "unsupported"),
        ("TRACE_LITTLE_ENDIAN::TRUETRACE_ENCODING::8 byte eventsTRACE_CYCLES_PER_SEC::9TRACE_CPU_NUM::1TRACE_SYSPAGE_LEN::0", "unsupported"),
    ];
    for (fields, want) in cases {
        let err = header_error(&header_with(fields));
        let ok = match want {
            "missing" => matches!(err, KevError::MissingField("CYCLES_PER_SEC")),
            "bad" => matches!(err, KevError::BadField { .. }),
            "syspage" => matches!(err, KevError::SyspageTooLarge { .. }),
            _ => matches!(err, KevError::Unsupported(_)),
        };
        assert!(ok, "{fields}: {err:?}");
    }
}

#[test]
fn reports_truncated_syspage() {
    let mut bytes = header_with(
        "TRACE_LITTLE_ENDIAN::TRUETRACE_CYCLES_PER_SEC::9TRACE_CPU_NUM::1TRACE_SYSPAGE_LEN::64",
    );
    bytes.extend_from_slice(&[0; 10]);
    assert!(matches!(
        header_error(&bytes),
        KevError::Truncated {
            what: "syspage",
            ..
        }
    ));
}

#[test]
fn reports_partial_last_slot_once_in_both_readers() {
    let mut bytes = file(&[slot(0, 0, 4, 1, 5, [7, 1]), slot(0, 1, 4, 1, 6, [8, 1])]);
    bytes.extend_from_slice(&[1, 2, 3]);
    for events in [read_all(&bytes).unwrap(), read_sorted(&bytes).unwrap()] {
        let errors: Vec<_> = events.iter().filter_map(|e| e.as_ref().err()).collect();
        assert_eq!(events.len(), 3);
        assert!(matches!(
            errors[..],
            [KevError::Truncated {
                what: "event slot",
                ..
            }]
        ));
    }
}

#[test]
fn keeps_reading_after_bad_slots() {
    let bytes = file(&[
        slot(3, 0, 4, 0xc0, 1, [0, 0]),  // end without begin
        slot(0, 9, 4, 1, 2, [0, 0]),     // CPU 9 in a 2-CPU trace
        slot(1, 0, 4, 0x140, 3, [1, 1]), // begin that never ends
        slot(0, 0, 4, 1, 4, [7, 1]),
    ]);
    for events in [read_all(&bytes).unwrap(), read_sorted(&bytes).unwrap()] {
        assert!(events
            .iter()
            .any(|e| matches!(e, Err(KevError::OrphanContinuation { .. }))));
        assert!(events
            .iter()
            .any(|e| matches!(e, Err(KevError::CpuOutOfRange { cpu: 9, .. }))));
        assert!(events
            .iter()
            .any(|e| matches!(e, Err(KevError::IncompleteCombine { .. }))));
        let good = events.iter().filter(|e| e.is_ok()).count();
        assert_eq!(good, 1);
    }
}

#[test]
fn decodes_wide_thread_and_user_events() {
    let text = b"Hello world\0\0\0\0\0";
    let word = |i: usize| u32::from_le_bytes(text[i..i + 4].try_into().unwrap());
    let bytes = file(&[
        slot(1, 0, 4, 13, 1, [7, 2]),
        slot(3, 0, 4, 13, 1, [21, 2]),
        slot(0, 0, 6, 111, 2, [1, 11]),
        slot(1, 0, 6, 555, 3, [word(0), word(4)]),
        slot(3, 0, 6, 555, 3, [word(8), word(12)]),
    ]);
    let events: Vec<_> = read_all(&bytes)
        .unwrap()
        .into_iter()
        .map(|e| e.unwrap())
        .collect();
    let EventKind::Thread(thread) = &events[0].kind else {
        panic!("{:?}", events[0])
    };
    assert_eq!((thread.pid, thread.tid), (7, 2));
    assert_eq!(thread.sched.unwrap().priority, 21);
    assert_eq!(events[1].kind, EventKind::User(UserData::Pair(1, 11)));
    assert_eq!(events[1].code, 111);
    assert_eq!(
        events[2].kind,
        EventKind::User(UserData::Text("Hello world".into()))
    );
    assert_eq!(
        events[2]
            .to_string()
            .split_once("EVENT:555")
            .unwrap()
            .1
            .trim(),
        "STR:\"Hello world\""
    );
}

#[test]
fn sorted_reader_survives_lying_buffer_framing() {
    // CPU 1's BUFFER claims 5 slots but no BUFFER_END follows; CPU 0's event must not be skipped.
    let bytes = file(&[
        slot(0, 1, 1, 1, 10, [0, 10]),
        slot(0, 1, 1, 2, 10, [1, 5]),
        slot(0, 0, 4, 1, 11, [7, 1]),
        slot(0, 1, 4, 1, 12, [8, 1]),
        slot(0, 1, 4, 1, 13, [8, 1]),
    ]);
    let events: Vec<_> = read_sorted(&bytes)
        .unwrap()
        .into_iter()
        .map(|e| e.unwrap())
        .collect();
    assert_eq!(events.len(), 5);
    assert_eq!(events.iter().filter(|e| e.cpu == 0).count(), 1);
}

#[test]
fn sorted_reader_keeps_event_stamped_with_another_cpu_in_buffer_order() {
    // CPU 1's buffer holds an event stamped CPU 0; it sits between CPU 0's
    // TIME and later event in time, and takes the buffer's clock high word.
    let bytes = file(&[
        slot(0, 0, 1, 1, 5, [1, 5]),
        slot(0, 1, 1, 1, 10, [1, 10]),
        slot(0, 1, 1, 2, 10, [1, 5]),
        slot(0, 0, 4, 1, 12, [7, 1]),
        slot(0, 1, 4, 1, 13, [8, 1]),
        slot(0, 1, 1, 4, 14, [0, 0]),
        slot(0, 0, 4, 1, 20, [7, 1]),
    ]);
    let events: Vec<_> = read_sorted(&bytes)
        .unwrap()
        .into_iter()
        .map(|e| e.unwrap())
        .collect();
    let lsbs: Vec<_> = events.iter().map(|e| (e.time.lsb(), e.cpu)).collect();
    let want = [(5, 0), (10, 1), (10, 1), (12, 0), (13, 1), (14, 1), (20, 0)];
    assert_eq!(lsbs, want);
    assert_eq!(events[3].time.cycles, 1 << 32 | 12);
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

#[test]
fn random_corruption_of_real_trace_never_panics() {
    let original = std::fs::read(KEV).unwrap();
    let mut next = rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..24 {
        let mut bytes = original.clone();
        for _ in 0..64 {
            let at = (next() as usize) % bytes.len();
            bytes[at] = next() as u8;
        }
        let cut = bytes.len() - (next() as usize) % 4096;
        bytes.truncate(cut);
        let _ = read_all(&bytes).map(|events| events.len());
        let _ = read_sorted(&bytes).map(|events| events.len());
    }
}

#[test]
fn random_slots_never_panic() {
    let mut next = rng(42);
    for _ in 0..64 {
        let mut bytes = header();
        for _ in 0..(next() % 2048) {
            bytes.extend_from_slice(&next().to_le_bytes());
        }
        let _ = read_all(&bytes).map(|events| events.len());
        let _ = read_sorted(&bytes).map(|events| events.len());
    }
}
