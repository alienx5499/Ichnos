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
use ichnos_report::doc;
use std::path::PathBuf;

/// The summary `ichnos` reports on the file at `path`.
fn from_file(path: &Path, config: &Config) -> Summary {
    let reader = SortedReader::from_path(path).unwrap();
    let header = reader.header().clone();
    ichnos_core::summarize(&header, reader, config).unwrap()
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

/// The page's analysis of a fixture, and the text `ichnos report` prints for it.
fn both(name: &str) -> (Analysis, String) {
    let path = fixture(name);
    let bytes = std::fs::read(&path).unwrap();
    let page = analysis(&path.display().to_string(), &bytes).unwrap();
    let cli = from_file(&path, &Config::default());
    (page, doc::text(&report::report(&path, &cli)))
}

#[test]
fn every_sample_reports_what_the_cli_reports() {
    // inversions, semaphore stalls, message-passing inversions, boosts, message-passing boosts
    let samples = [
        ("inversion-bad.kev", [16, 0, 0, 0, 0], false),
        ("inversion-fixed.kev", [0, 0, 0, 40, 0], true),
        ("inversion-sem.kev", [0, 13, 0, 0, 0], false),
        ("inversion-ipc-bad.kev", [0, 0, 74, 0, 0], false),
        ("inversion-ipc-fixed.kev", [0, 0, 0, 0, 1], true),
    ];
    for (name, counts, passed) in samples {
        let (page, cli) = both(name);
        let s = &page.summary;
        let seen = [
            s.inversions.len(),
            s.sem_stalls.len(),
            s.ipc_inversions.len(),
            s.boosts.len(),
            s.ipc_boosts.len(),
        ];
        assert_eq!(seen, counts, "{name}");
        assert_eq!(doc::text(&page.report), cli, "{name}");
        assert_eq!(page.passed, passed, "{name}");
    }
}

#[test]
fn gate_names_the_worst_inversion() {
    let (page, _) = both("inversion-bad.kev");
    let gate = doc::text(&page.gate);
    assert!(gate.contains("gate: FAIL, 1 of 2 checks failed"), "{gate}");
    assert!(gate.contains("FAIL    no_inversions"), "{gate}");
    assert!(gate.contains("worst 25.01 ms"), "{gate}");
    assert_eq!(page.verdict, "inversion gate: FAIL, 1 of 2 checks failed");
    let Block::Table { rows, .. } = &page.gate[1] else {
        panic!("no gate table");
    };
    let failed: Vec<bool> = rows.iter().map(|r| r[0] == "FAIL").collect();
    assert_eq!(page.gate_failed, failed);
    assert!(failed.contains(&true));
}

#[test]
fn cards_count_the_findings_the_page_marks() {
    let (page, _) = both("inversion-bad.kev");
    let shown: Vec<_> = page
        .cards
        .iter()
        .map(|c| (c.key, c.value.as_str(), c.bad))
        .collect();
    assert_eq!(
        shown,
        [
            ("inversions", "16", true),
            ("sem", "0", false),
            ("ipc", "0", false),
            ("boosts", "0", false),
            ("misses", "16 of 300", true),
        ]
    );
    let (fixed, _) = both("inversion-fixed.kev");
    assert_eq!(fixed.cards[3].value, "40");
}

#[test]
fn json_carries_blocks_and_summary() {
    let bytes = std::fs::read(fixture("inversion-sem.kev")).unwrap();
    let json: serde_json::Value = serde_json::from_str(
        &serde_json::to_string(&analysis("inversion-sem.kev", &bytes).unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(json["report"][0]["kind"], "title");
    assert_eq!(
        json["report"][0]["value"],
        "ichnos report: inversion-sem.kev"
    );
    assert_eq!(json["summary"]["sem_stalls"].as_array().unwrap().len(), 13);
    assert_eq!(json["passed"], false);
}

#[test]
fn other_files_get_a_clear_error() {
    let err = analysis("notes.txt", b"hello, not a trace").err().unwrap();
    assert!(
        err.starts_with("unreadable trace: not a .kev file"),
        "{err}"
    );
    let bytes = std::fs::read(fixture("inversion-bad.kev")).unwrap();
    let err = analysis("cut.kev", &bytes[..bytes.len() / 2])
        .err()
        .unwrap();
    assert!(err.starts_with("corrupt trace: "), "{err}");
}

#[test]
fn a_trace_without_the_run_marker_covers_all_processes() {
    let bytes = std::fs::read(fixture("boot.kev")).unwrap();
    let page = analysis("boot.kev", &bytes).unwrap();
    assert!(page.summary.process.is_none());
    let all = from_file(&fixture("boot.kev"), &Config::new(Scope::All, 0));
    let json = |s: &Summary| serde_json::to_string(s).unwrap();
    assert_eq!(json(&page.summary), json(&all));
}

#[test]
fn the_loader_frame_shows_the_shared_splash_glyphs() {
    let shared = splash::frame(400, 97, 35, 9).unwrap();
    let page: serde_json::Value =
        serde_json::from_str(&splash_frame(400.0, 97, 35, 9).unwrap()).unwrap();
    let row = |spans: &serde_json::Value| -> String {
        let spans = spans.as_array().unwrap().iter();
        spans.map(|s| s["text"].as_str().unwrap()).collect()
    };
    let rows: Vec<String> = page["lines"].as_array().unwrap().iter().map(row).collect();
    assert_eq!(rows, shared.text());
    assert_eq!(splash_frame(0.0, 40, 10, 9).unwrap(), "null");
}
