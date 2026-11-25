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

//! The `ichnos` binary on the committed bad and fixed captures.

use std::path::PathBuf;
use std::process::{Command, Output};

fn fixture(name: &str) -> String {
    format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn tmp(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn ichnos(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ichnos"))
        .args(args)
        .env_remove("GITHUB_ACTIONS")
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn fixed_baseline(name: &str) -> String {
    let path = tmp(name).display().to_string();
    let out = ichnos(&["baseline", &fixture("inversion-fixed.kev"), "-o", &path]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    path
}

#[test]
fn gate_fails_bad_and_passes_fixed() {
    let baseline = fixed_baseline("gate-baseline.json");
    let bad = ichnos(&[
        "gate",
        &fixture("inversion-bad.kev"),
        "--baseline",
        &baseline,
    ]);
    assert_eq!(bad.status.code(), Some(1), "{bad:?}");
    assert!(stdout(&bad).contains("FAIL    inversions"));
    assert!(stdout(&bad).ends_with("gate: FAIL, 8 of 8 checks failed\n"));

    let fixed = ichnos(&[
        "gate",
        &fixture("inversion-fixed.kev"),
        "--baseline",
        &baseline,
        "--fail-on-inversion",
    ]);
    assert_eq!(fixed.status.code(), Some(0), "{fixed:?}");
    assert!(stdout(&fixed).ends_with("gate: PASS\n"));
}

#[test]
fn report_json_lists_the_bad_inversions() {
    let out = ichnos(&["report", &fixture("inversion-bad.kev"), "--format", "json"]);
    assert_eq!(out.status.code(), Some(0));
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["inversions"].as_array().unwrap().len(), 16);
    assert_eq!(json["inversion_totals"]["count"], 16);
    assert_eq!(json["markers"]["deadline_misses"], 16);
}

#[test]
fn text_and_markdown_reports_name_the_threads() {
    let text = stdout(&ichnos(&["report", &fixture("inversion-bad.kev")]));
    assert!(text.contains("Priority inversions: 16"));
    assert!(text.contains("tid 2 prio 10  tid 4 prio 30  tid 3 prio 20"));
    let md = stdout(&ichnos(&[
        "report",
        &fixture("inversion-fixed.kev"),
        "--format",
        "md",
    ]));
    assert!(md.contains("#### Priority inversions: 0"));
    assert!(md.contains("#### Priority inheritance boosts: 40"));
    assert!(md.contains(r"| tid 2 prio 10 -\> 30 |"));
}

#[test]
fn inversions_prints_one_line_each() {
    let bad = ichnos(&["inversions", &fixture("inversion-bad.kev")]);
    assert_eq!(bad.status.code(), Some(0));
    assert_eq!(stdout(&bad).lines().count(), 16);
    // README and the codelab quote these lines, so they must not drift.
    let quoted = std::fs::read_to_string(fixture("inversion-bad.inversions.txt")).unwrap();
    assert_eq!(stdout(&bad), quoted);
    for clean in ["inversion-fixed.kev", "inversion-ipc-fixed.kev"] {
        let out = ichnos(&["inversions", &fixture(clean)]);
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(stdout(&out), "", "{clean}");
    }
}

#[test]
fn inversions_lists_message_passing_and_semaphore_kinds() {
    let ipc = stdout(&ichnos(&["inversions", &fixture("inversion-ipc-bad.kev")]));
    assert_eq!(ipc.lines().count(), 74);
    assert!(ipc.lines().all(|l| l.starts_with("ipc: at ")), "{ipc}");
    assert!(ipc.starts_with(
        "ipc: at 1.039 s for 19.99 ms: message to chid 0x1 (coid 0x40000001), client tid 4 prio 30 waited on server tid 2 prio 10, medium tid 3 prio 20 on cpu 0\n"
    ));
    let sem = stdout(&ichnos(&["inversions", &fixture("inversion-sem.kev")]));
    assert_eq!(sem.lines().count(), 13);
    assert!(sem.lines().all(|l| l.starts_with("sem: at ")), "{sem}");
    assert!(sem.starts_with(
        "sem: at 1.377 s for 21.18 ms: semaphore 0x2b2ec24c48, waiter tid 4 prio 30, medium tid 3 prio 20 on cpu 0, likely holder tid 2 prio 10\n"
    ));
}

#[test]
fn bad_input_exits_2_with_the_file_name() {
    let whole = std::fs::read(fixture("inversion-bad.kev")).unwrap();
    let truncated = tmp("truncated.kev");
    std::fs::write(&truncated, &whole[..200_000]).unwrap();
    let garbage = tmp("garbage.kev");
    std::fs::write(&garbage, b"\x00\x01not a trace").unwrap();
    for path in [truncated, garbage, tmp("missing.kev")] {
        let path = path.display().to_string();
        for args in [vec!["report", &path], vec!["inversions", &path]] {
            let out = ichnos(&args);
            assert_eq!(out.status.code(), Some(2), "{args:?}");
            assert!(String::from_utf8_lossy(&out.stderr).contains(&path));
        }
    }
    let not_baseline = ichnos(&[
        "gate",
        &fixture("inversion-fixed.kev"),
        "--baseline",
        &fixture("boot.traceprinter.txt"),
    ]);
    assert_eq!(not_baseline.status.code(), Some(2));
    let usage = ichnos(&["report", "--pid", "1", "--all", &fixture("boot.kev")]);
    assert_eq!(usage.status.code(), Some(2));
}

#[test]
fn junit_and_annotations_report_each_check() {
    let baseline = fixed_baseline("junit-baseline.json");
    let junit = tmp("gate.xml").display().to_string();
    let out = Command::new(env!("CARGO_BIN_EXE_ichnos"))
        .args([
            "gate",
            &fixture("inversion-bad.kev"),
            "--baseline",
            &baseline,
        ])
        .args(["--fail-on-inversion", "--junit", &junit])
        .env("GITHUB_ACTIONS", "true")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let annotations = stdout(&out)
        .lines()
        .filter(|l| l.starts_with("::error title=ichnos gate%3A "))
        .count();
    assert_eq!(annotations, 9);

    let xml = std::fs::read_to_string(junit).unwrap();
    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"));
    assert!(xml.contains("tests=\"10\" failures=\"9\" skipped=\"0\""));
    assert_eq!(xml.matches("<testcase ").count(), 10);
    assert_balanced(&xml);
}

/// Every element opened is closed in order; attribute values hold no `<`.
fn assert_balanced(xml: &str) {
    let mut open: Vec<&str> = Vec::new();
    for tag in xml.split('<').skip(1).map(|t| &t[..t.find('>').unwrap()]) {
        if tag.starts_with('?') || tag.ends_with('/') {
            continue;
        }
        if let Some(closing) = tag.strip_prefix('/') {
            assert_eq!(open.pop(), Some(closing), "unbalanced at </{closing}>");
        } else {
            open.push(tag.split_whitespace().next().unwrap());
        }
    }
    assert!(open.is_empty(), "unclosed: {open:?}");
}

#[cfg(feature = "tui")]
#[test]
fn tui_refuses_piped_stdout() {
    let out = ichnos(&["tui", &fixture("inversion-bad.kev")]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("tui needs a terminal"));
}

#[test]
fn sem_run_reports_stalls_and_fails_the_gate() {
    let sem = fixture("inversion-sem.kev");
    let text = stdout(&ichnos(&["report", &sem]));
    assert!(text.contains("Priority inversions: 0\n"), "{text}");
    assert!(
        text.contains("Semaphore stalls: 13, worst 25.02 ms"),
        "{text}"
    );
    assert!(text.contains("tid 4 prio 30  tid 3 prio 20   tid 2 prio 10"));
    assert!(text.contains("no owner, so no priority inheritance applies"));
    let md = stdout(&ichnos(&["report", &sem, "--format", "md"]));
    assert!(md.contains("#### Semaphore stalls: 13"), "{md}");
    let json = ichnos(&["report", &sem, "--format", "json"]);
    let json: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(json["sem_stalls"].as_array().unwrap().len(), 13);
    let bad = stdout(&ichnos(&["report", &fixture("inversion-bad.kev")]));
    assert!(!bad.contains("Semaphore stalls"), "{bad}");

    let baseline = fixed_baseline("sem-baseline.json");
    let gate = |extra: &[&str]| {
        let mut args = vec!["gate", &sem, "--baseline", &baseline];
        args.extend(extra);
        ichnos(&args)
    };
    let strict = gate(&["--fail-on-inversion"]);
    assert_eq!(strict.status.code(), Some(1), "{strict:?}");
    assert!(stdout(&strict).contains("FAIL    no_sem_stalls        1 of 1 run(s)"));
    assert!(!stdout(&gate(&[])).contains("no_sem_stalls"));
}

#[test]
fn ipc_run_reports_message_passing_inversions_and_gates_them() {
    let bad = fixture("inversion-ipc-bad.kev");
    let fixed = fixture("inversion-ipc-fixed.kev");
    let text = stdout(&ichnos(&["report", &bad]));
    assert!(
        text.contains("Message-passing inversions: 74, worst 25.05 ms"),
        "{text}"
    );
    assert!(text.contains("0x1   0x40000001  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20"));
    let md = stdout(&ichnos(&["report", &bad, "--format", "md"]));
    assert!(md.contains("#### Message-passing inversions: 74"), "{md}");
    let json = ichnos(&["report", &bad, "--format", "json"]);
    let json: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(json["ipc_inversions"].as_array().unwrap().len(), 74);
    let text = stdout(&ichnos(&["report", &fixed]));
    assert!(!text.contains("Message-passing inversions"), "{text}");
    assert!(text.contains("Message-passing boosts: 1"), "{text}");
    assert!(
        text.contains("tid 2 prio 10 -> 30  tid 4 prio 30"),
        "{text}"
    );
    let mutex = stdout(&ichnos(&["report", &fixture("inversion-bad.kev")]));
    assert!(!mutex.contains("Message-passing"), "{mutex}");

    let base = tmp("ipc-baseline.json").display().to_string();
    let out = ichnos(&["baseline", &fixed, "-o", &base]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let gate = |trace: &str, extra: &[&str]| {
        let mut args = vec!["gate", trace, "--baseline", &base];
        args.extend(extra);
        ichnos(&args)
    };
    let strict = gate(&bad, &["--fail-on-inversion"]);
    assert_eq!(strict.status.code(), Some(1), "{strict:?}");
    assert!(stdout(&strict).contains("FAIL    no_ipc_inversions    1 of 1 run(s)"));
    let ok = gate(&fixed, &["--fail-on-inversion"]);
    assert_eq!(ok.status.code(), Some(0), "{ok:?}");
    assert!(stdout(&ok).contains("pass    no_ipc_inversions    no message-passing"));
    assert!(!stdout(&gate(&bad, &[])).contains("no_ipc_inversions"));
    let mutex = gate(&fixture("inversion-bad.kev"), &["--fail-on-inversion"]);
    assert!(!stdout(&mutex).contains("no_ipc_inversions"));
}

#[test]
fn stock_trace_report_marks_open_waits_and_names_processes() {
    let out = ichnos(&["report", &fixture("boot.kev"), "--all"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let text = stdout(&out);
    assert!(
        text.contains("Worst wakeup latency: 5 of 48 threads"),
        "{text}"
    );
    assert!(text.contains("  126988/20 io-sock  "), "{text}");
    assert!(
        text.contains("semaphore  28     2.004 s (open at trace start and end)"),
        "{text}"
    );
    // a demo trace keeps its marker latency and no wakeup table
    let demo = stdout(&ichnos(&["report", &fixture("inversion-bad.kev")]));
    assert!(!demo.contains("Worst wakeup latency"), "{demo}");
}
