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
use crate::doc;
use ichnos_core::{Inversion, ThreadPrio};

#[test]
fn chained_owner_names_the_mutex_owner_then_the_chain_end() {
    let prio = |tid, priority| ThreadPrio {
        pid: 1,
        tid,
        priority,
    };
    let mut i = Inversion {
        sync_p: 0x10,
        owner: prio(2, 10),
        chain_end: None,
        waiter: prio(4, 30),
        medium: prio(3, 20),
        start_ns: 0,
        duration_ns: 1,
        cpu: 0,
        medium_ns: 1,
    };
    assert_eq!(owner(&i), "tid 2 prio 10");
    i.chain_end = Some(prio(6, 5));
    assert_eq!(owner(&i), "tid 2 prio 10, itself waiting on tid 6 prio 5");
}

#[test]
fn hostile_trace_text_keeps_one_line_per_record() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/inversion-bad.kev"
    ));
    let reader = ichnos_kev::SortedReader::from_path(path).unwrap();
    let header = reader.header().clone();
    let mut s = ichnos_core::summarize(&header, reader, &Default::default()).unwrap();
    let plain = (
        doc::text(&report(path, &s)),
        doc::markdown(&report(path, &s)),
    );
    let evil = "demo\r\n::error title=x::pwned\n| `y` | <b>&amp;";
    s.process.as_mut().unwrap().name = Some(evil.into());
    s.run_start = Some(evil.into());
    let text = doc::text(&report(path, &s));
    let md = doc::markdown(&report(path, &s));
    assert_eq!(text.lines().count(), plain.0.lines().count());
    assert_eq!(md.lines().count(), plain.1.lines().count());
    assert!(!text.lines().any(|l| l.trim_start().starts_with("::")));
    assert!(text.contains(r"run: demo\u{d}\u{a}::error title=x::pwned\u{a}| `y`"));
    assert!(
        md.contains(r"- run: demo\\u{d}\\u{a}::error title=x::pwned\\u{a}\| \`y\` \| \<b\>\&amp;")
    );
}

#[test]
fn worst_wait_is_shown_from_trace_start() {
    let s = crate::test_summary::SummaryBuilder::new()
        .sem_wait(1, 4, 2_000_000, 3_000)
        .build();
    let text = doc::text(&report(Path::new("t.kev"), &s));
    assert!(text.contains("  process: pid 1 (demo)\n"), "{text}");
    assert!(
        text.contains("  semaphore  1      3.0 us  -       tid 4 prio 10  -      2.00 ms\n"),
        "{text}"
    );
}
