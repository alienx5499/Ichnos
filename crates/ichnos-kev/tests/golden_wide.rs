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

//! Compares the reader with `traceprinter` on the wide-mode (`tracelogger -w`)
//! inversion captures: scheduling parameters, the workload's user-event
//! markers (codes in qnx/README.md) and mutex kernel-call fields.

mod common;

use common::{assert_same_events, fixture, our_fields, parse_int, printed, Printed};
use ichnos_kev::{Event, EventKind, KevReader, SortedReader, SyncCall, ThreadState, UserData};
use std::collections::BTreeMap;

struct Capture {
    events: Vec<Event>,
    printed: Vec<Printed>,
}

fn capture(mode: &str) -> Capture {
    let kev = fixture(&format!("inversion-{mode}.kev"));
    let (header, printed) = printed(&fixture(&format!("inversion-{mode}.traceprinter.txt")));
    let reader = SortedReader::from_path(&kev).unwrap();
    for (key, value) in &header {
        assert_eq!(reader.header().get(key), Some(value.as_str()), "{key}");
    }
    let args = reader.header().get("TRACELOGGER_ARGS").unwrap();
    assert!(args.contains(" -w "), "not a wide capture: {args}");
    Capture {
        events: common::sorted_events(&kev),
        printed,
    }
}

fn pairs(c: &Capture) -> impl Iterator<Item = (&Event, &Printed)> {
    c.events.iter().zip(&c.printed)
}

#[test]
fn bad_events_match() {
    let c = capture("bad");
    assert_eq!(assert_same_events(&c.events, &c.printed), 21_628);
}

#[test]
fn fixed_events_match() {
    let c = capture("fixed");
    assert_eq!(assert_same_events(&c.events, &c.printed), 21_081);
}

/// Every state change carries priority and policy, printed as traceprinter
/// does; thread create/destroy events stay two words even in wide mode.
fn assert_thread_sched(mode: &str) {
    let c = capture(mode);
    let mut checked = 0;
    for (e, p) in pairs(&c) {
        if let EventKind::Thread(t) = &e.kind {
            let lifecycle = matches!(t.state, ThreadState::Create | ThreadState::Destroy);
            assert_eq!(t.sched.is_some(), !lifecycle, "{e}");
            assert_eq!(our_fields(e), p.fields, "{e}");
            checked += 1;
        }
    }
    assert!(checked > 5000, "{checked} thread events");
}

#[test]
fn thread_priority_and_policy_match() {
    assert_thread_sched("bad");
    assert_thread_sched("fixed");
}

/// User events decode as the workload wrote them: text for codes 1 and 2,
/// integer pairs for the rest, with the same values traceprinter shows.
fn assert_markers(mode: &str, misses: usize) {
    let c = capture(mode);
    let mut by_code: BTreeMap<u16, Vec<&UserData>> = BTreeMap::new();
    for (e, p) in pairs(&c) {
        let EventKind::User(data) = &e.kind else {
            continue;
        };
        by_code.entry(e.code).or_default().push(data);
        match data {
            UserData::Text(text) => {
                assert!(
                    p.fields.join(" ").starts_with(&format!("STR:\"{text}\",")),
                    "{e}"
                );
            }
            // traceprinter also prints d0 as a C string; only the words are reliable.
            UserData::Pair(d0, d1) => {
                let want = [format!("d0:0x{d0:08x}"), format!("d1:0x{d1:08x}")];
                assert_eq!(p.fields[p.fields.len() - 2..], want, "{e}");
            }
            UserData::Words(_) => panic!("binary user event: {e}"),
        }
    }
    let text = |code| match by_code[&code][..] {
        [UserData::Text(t)] => t.clone(),
        ref other => panic!("code {code}: {other:?}"),
    };
    assert!(text(1).starts_with(&format!("ichnos-demo mode={mode} period_us=10000")));
    let summary = text(2);
    assert!(
        summary.contains(&format!("loops=300 misses={misses} ")),
        "{summary}"
    );
    let count = |code| by_code.get(&code).map_or(0, Vec::len);
    assert_eq!((count(10), count(11), count(12)), (300, 300, misses));
    assert_eq!(count(20), count(21));
    assert_eq!(count(21), count(22));
    for data in [20, 21, 22].iter().flat_map(|code| &by_code[code]) {
        assert!(
            matches!(data, UserData::Pair(role, _) if *role <= 2),
            "{data:?}"
        );
    }
}

#[test]
fn bad_user_markers_match() {
    assert_markers("bad", 16);
}

#[test]
fn fixed_user_markers_match() {
    assert_markers("fixed", 0);
}

/// `sync_p`, `count` and `owner` on mutex lock/unlock entry match traceprinter.
/// Returns the owner tids seen on locks of `mutex`'s address.
fn assert_mutex_fields(c: &Capture) -> BTreeMap<u64, Vec<u32>> {
    let mut owners: BTreeMap<u64, Vec<u32>> = BTreeMap::new();
    let mut checked = 0;
    for (e, p) in pairs(c) {
        let EventKind::KernelCall(call) = &e.kind else {
            continue;
        };
        let (args, lock) = match call.sync_call() {
            Some(SyncCall::MutexLock(Some(a))) => (a, true),
            Some(SyncCall::MutexUnlock(Some(a))) => (a, false),
            _ => continue,
        };
        let field = |name: &str| {
            let prefix = format!("{name}:");
            let f = p.fields.iter().find_map(|f| f.strip_prefix(&prefix));
            f.unwrap_or_else(|| panic!("{name} missing for {e}"))
                .to_owned()
        };
        assert_eq!(field("sync_p"), format!("0x{:016x}", args.sync_p), "{e}");
        assert_eq!(parse_int(&field("count")), args.count as i32, "{e}");
        assert_eq!(parse_int(&field("owner")), args.owner as i32, "{e}");
        if lock {
            owners
                .entry(args.sync_p)
                .or_default()
                .push(args.owner & 0xffff);
        }
        checked += 1;
    }
    assert!(checked > 100, "{checked} mutex calls");
    owners
}

/// In both modes high blocks on the shared mutex while low (tid 2) owns it.
#[test]
fn mutex_lock_fields_name_the_owner() {
    for mode in ["bad", "fixed"] {
        let owners = assert_mutex_fields(&capture(mode));
        let contended = owners
            .values()
            .map(|tids| tids.iter().filter(|&&t| t == 2).count());
        assert!(contended.max().unwrap() >= 30, "{mode}: {owners:?}");
    }
}

/// The `--lock sem` capture lines up event by event, including the CPU 1
/// event the kernel wrote inside CPU 0's buffer (offset 157789), and each
/// semaphore wait entry carries its `sync_p`.
#[test]
fn sem_events_and_wait_addresses_match() {
    let c = capture("sem");
    assert_eq!(assert_same_events(&c.events, &c.printed), 24_840);
    assert!(c.events.iter().any(|e| e.offset == 157_789 && e.cpu == 1));
    let mut checked = 0;
    for (e, p) in pairs(&c) {
        let EventKind::KernelCall(call) = &e.kind else {
            continue;
        };
        if let Some(SyncCall::SemWait(Some(sync_p))) = call.sync_call() {
            let want = format!("sync_p:0x{sync_p:016x}");
            assert!(p.fields.contains(&want), "{e}: {:?}", p.fields);
            checked += 1;
        }
    }
    assert!(checked > 30, "{checked} sem waits");
}

/// Both readers yield every event exactly once, whichever buffer holds it.
#[test]
fn sorted_reader_keeps_every_file_event() {
    for name in ["boot", "inversion-bad", "inversion-fixed", "inversion-sem"] {
        let kev = fixture(&format!("{name}.kev"));
        let file = std::io::BufReader::new(std::fs::File::open(&kev).unwrap());
        let key = |e: &Event| (e.offset, e.cpu);
        let mut file_order: Vec<_> = KevReader::new(file)
            .unwrap()
            .map(|e| key(&e.unwrap()))
            .collect();
        let mut sorted: Vec<_> = common::sorted_events(&kev).iter().map(key).collect();
        file_order.sort_unstable();
        sorted.sort_unstable();
        assert_eq!(sorted, file_order, "{name}");
    }
}
