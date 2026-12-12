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

//! A crafted trace whose names and markers carry terminal escapes, workflow
//! commands, Markdown and XML syntax and invalid UTF-8: the `ichnos` binary
//! must print all of it escaped in every format.

use std::path::PathBuf;
use std::process::{Command, Output};

/// Clears the screen, sets the terminal title, forges a line and a command.
const EVIL: &[u8] = b"\x1b[2J\x1b]0;owned\x07\r\n::error::pwned | `tick` <a href=\"x\">&amp;</a> \xc2\x9b31m \xff\xfe";
/// User text events must be printable bytes and UTF-8, so no ESC or `\xff` here.
const EVIL_MARKER: &[u8] = b"go\r\n::error::pwned | `tick` <a>&amp; \xc2\x9b31m";

fn header() -> Vec<u8> {
    let mut out = b"TRACE_HEADER_BEGIN::TRACE_LITTLE_ENDIAN::TRUETRACE_CYCLES_PER_SEC::1000\
TRACE_CPU_NUM::1TRACE_SYSPAGE_LEN::0TRACE_SYSNAME::"
        .to_vec();
    out.extend_from_slice(EVIL);
    out.extend_from_slice(b"TRACE_MACHINE::");
    out.extend_from_slice(EVIL);
    out.extend_from_slice(b"TRACE_HEADER_END::");
    out
}

/// part: 0 simple, 1 begin, 2 continue, 3 end; class 4 is process/thread, 6 user.
fn slot(part: u32, class: u32, code: u32, lsb: u32, data: [u32; 2]) -> Vec<u8> {
    let header = part << 30 | class << 10 | code;
    [header, lsb, data[0], data[1]]
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .collect()
}

/// One combine event: `words` then `text`, NUL-terminated and padded to whole slots.
fn combine(class: u32, code: u32, lsb: u32, words: &[u32], text: &[u8]) -> Vec<u8> {
    let mut bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    bytes.extend_from_slice(text);
    bytes.resize((bytes.len() / 8 + 1) * 8, 0);
    let pairs: Vec<[u32; 2]> = bytes
        .chunks(8)
        .map(|c| {
            let word = |i: usize| u32::from_le_bytes(c[i..i + 4].try_into().unwrap());
            [word(0), word(4)]
        })
        .collect();
    let last = pairs.len() - 1;
    let part = |i: usize| match i {
        0 => 1,
        i if i == last => 3,
        _ => 2,
    };
    let slots = pairs.iter().enumerate();
    slots
        .flat_map(|(i, p)| slot(part(i), class, code, lsb, *p))
        .collect()
}

fn hostile_trace() -> String {
    let mut bytes = header();
    bytes.extend(slot(0, 4, 1, 10, [7, 1])); // pid 7 tid 1 running
    bytes.extend(combine(4, 0xc0, 11, &[1, 7], EVIL)); // process name
    bytes.extend(combine(4, 0x140, 12, &[7, 1], EVIL)); // thread name
    bytes.extend(combine(6, 1, 13, &[], EVIL_MARKER)); // run-start marker

    // One file per call: parallel tests must not rewrite a trace another test reads.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("hostile-{n}.kev"));
    std::fs::write(&path, bytes).unwrap();
    path.display().to_string()
}

fn ichnos(args: &[&str]) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_ichnos"))
        .args(args)
        .env("GITHUB_ACTIONS", "true")
        .output()
        .unwrap();
    for stream in [&out.stdout, &out.stderr] {
        assert_clean(&String::from_utf8(stream.clone()).unwrap());
    }
    out
}

/// No raw control character, and no line a CI runner would read as a command
/// other than the gate's own annotations.
fn assert_clean(out: &str) {
    let control = out.chars().find(|&c| c.is_control() && c != '\n');
    assert_eq!(control, None, "raw control character in:\n{out}");
    for line in out.lines() {
        let ours = line.starts_with("::error title=ichnos gate%3A ");
        assert!(ours || !line.trim_start().starts_with("::"), "{line}");
    }
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

#[test]
fn text_report_escapes_trace_strings() {
    let trace = hostile_trace();
    let out = ichnos(&["report", &trace]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let text = stdout(&out);
    let process = text.lines().find(|l| l.contains("process: pid 7")).unwrap();
    assert!(process.contains(r"(\u{1b}[2J\u{1b}]0;owned\u{7}\u{d}\u{a}::error::pwned"));
    assert!(process.contains(r"\u{9b}31m"), "{process}");
    assert!(process.ends_with("\u{fffd}\u{fffd})"), "{process}");
    assert!(text.contains(r"run: go\u{d}\u{a}::error::pwned | `tick`"));
    assert_eq!(
        text.matches("pwned").count(),
        4,
        "trace, process and run lines"
    );
}

#[test]
fn markdown_report_escapes_trace_strings() {
    let trace = hostile_trace();
    let out = ichnos(&["report", &trace, "--format", "md"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let md = stdout(&out);
    for line in md.lines().filter(|l| l.contains("pwned")) {
        assert!(
            line.starts_with("- "),
            "trace text outside a list item: {line}"
        );
        assert!(line.contains(r"pwned \| \`tick\` \<a"), "{line}");
        let chars: Vec<char> = line.chars().collect();
        let raw = (1..chars.len()).find(|&i| "|`<>&".contains(chars[i]) && chars[i - 1] != '\\');
        assert_eq!(raw, None, "unescaped Markdown syntax in {line}");
    }
    for line in md.lines().filter(|l| l.starts_with('|')) {
        assert!(line.ends_with(" |") || line.ends_with("---|"), "{line}");
    }
}

#[test]
fn json_report_keeps_trace_strings_as_data() {
    let trace = hostile_trace();
    let out = ichnos(&["report", &trace, "--format", "json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let lossy = String::from_utf8_lossy(EVIL);
    assert_eq!(json["process"]["name"], *lossy);
    assert_eq!(json["trace"]["machine"], *lossy);
    assert_eq!(json["run_start"], std::str::from_utf8(EVIL_MARKER).unwrap());
}

#[test]
fn inversions_and_gate_stay_clean() {
    let trace = hostile_trace();
    let inversions = ichnos(&["inversions", &trace]);
    assert_eq!(inversions.status.code(), Some(0), "{inversions:?}");

    let tmp = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let baseline = tmp.join("hostile-baseline.json").display().to_string();
    let junit = tmp.join("hostile.xml").display().to_string();
    let made = ichnos(&["baseline", &trace, "-o", &baseline]);
    assert_eq!(made.status.code(), Some(0), "{made:?}");
    let gate = ichnos(&["gate", &trace, "--baseline", &baseline])
        .status
        .code();
    assert!(matches!(gate, Some(0 | 1)));
    let args = ["gate", &trace, "--baseline", &baseline, "--junit", &junit];
    ichnos(&[&args[..], &["--fail-on-inversion"]].concat());

    let xml = std::fs::read_to_string(junit).unwrap();
    assert_clean(&xml);
    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"));
    assert!(xml.ends_with("</testsuites>\n"));
    assert_eq!(
        xml.matches("<testcase ").count(),
        xml.matches("</testcase>").count()
    );
    assert!(
        !xml.contains("pwned"),
        "trace text has no place in the gate"
    );
}

#[test]
fn error_paths_print_escaped() {
    let out = ichnos(&["report", "missing-\u{1b}[2J\r\n::error::pwned.kev"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains(r"missing-\u{1b}[2J\u{d}\u{a}::error::pwned.kev: cannot read"));
}
