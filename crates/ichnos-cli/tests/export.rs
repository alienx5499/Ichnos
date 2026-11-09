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

//! `ichnos export` on the committed bad capture.

use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Output};

fn fixture(name: &str) -> String {
    format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn ichnos(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ichnos"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn chrome_export_holds_slices_markers_and_every_inversion() {
    let trace = fixture("inversion-bad.kev");
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("bad.chrome.json");
    let usage = ichnos(&["export", &trace, "--format", "chrome"]);
    assert_eq!(usage.status.code(), Some(2), "-o is required");
    let out = ichnos(&[
        "export",
        &trace,
        "--format",
        "chrome",
        "-o",
        path.to_str().unwrap(),
    ]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");

    let bytes = std::fs::read(&path).unwrap();
    // about 1.3 MB from a 757 KB trace; a blow-up would show here
    assert!(bytes.len() < 4 * std::fs::metadata(&trace).unwrap().len() as usize);
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    let records = json.as_array().expect("a JSON array of trace events");
    for r in records {
        assert!(
            r["name"].is_string() && r["pid"].is_u64() && r["tid"].is_u64(),
            "{r}"
        );
        assert!(["X", "i", "M"].contains(&r["ph"].as_str().unwrap()), "{r}");
        if r["ph"] == "X" {
            assert!(r["ts"].as_f64().unwrap() >= 0.0, "{r}");
            assert!(r["dur"].as_f64().unwrap() >= 0.0, "{r}");
        }
    }
    let count = |name: &str, ph: &str| {
        let hit = |r: &&Value| r["name"] == name && r["ph"] == ph;
        records.iter().filter(hit).count()
    };
    let listed = ichnos(&["inversions", &trace]).stdout;
    let listed = String::from_utf8(listed).unwrap().lines().count();
    assert_eq!(count("priority inversion", "X"), listed);
    assert_eq!(listed, 16);
    assert_eq!(count("deadline miss", "i"), 16);
    assert!(count("RUNNING", "X") > 1000);
    assert!(count("MUTEX", "X") > 0);
    let track = |r: &&Value| r["args"]["name"] == "ichnos: inversions";
    assert_eq!(records.iter().filter(track).count(), 1);
}

#[test]
fn failed_export_leaves_no_partial_file_and_keeps_old_output() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("export-truncated");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let good_trace = fixture("inversion-bad.kev");
    let bytes = std::fs::read(&good_trace).unwrap();
    // the header survives; the events stop part way through a slot
    let truncated = dir.join("truncated.kev");
    std::fs::write(&truncated, &bytes[..bytes.len() / 2 + 3]).unwrap();
    let truncated = truncated.to_str().unwrap();
    let out = dir.join("out.json");
    let run = |trace: &str| ichnos(&["export", trace, "-o", out.to_str().unwrap()]);
    let listing = || {
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };

    let failed = run(truncated);
    assert_eq!(failed.status.code(), Some(2), "{failed:?}");
    let stderr = String::from_utf8(failed.stderr).unwrap();
    assert!(stderr.contains("corrupt trace"), "{stderr}");
    assert_eq!(listing(), ["truncated.kev"], "no output, no temp file");

    let ok = run(&good_trace);
    assert_eq!(ok.status.code(), Some(0), "{ok:?}");
    let good = std::fs::read(&out).unwrap();
    serde_json::from_slice::<Value>(&good).unwrap();

    let failed = run(truncated);
    assert_eq!(failed.status.code(), Some(2), "{failed:?}");
    assert_eq!(
        std::fs::read(&out).unwrap(),
        good,
        "earlier output untouched"
    );
    assert_eq!(listing(), ["out.json", "truncated.kev"]);
}
