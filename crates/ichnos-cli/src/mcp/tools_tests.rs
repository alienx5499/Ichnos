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

//! Tool handlers on the committed fixtures.

use super::*;

fn fixture(name: &str) -> String {
    format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn list_inversions_caps_and_counts() {
    let r = call(
        "list_inversions",
        json!({"path": fixture("inversion-bad.kev"), "limit": 3}),
    )
    .unwrap();
    assert_eq!(r["isError"], false);
    let data = &r["structuredContent"];
    assert_eq!(
        (data["total"].clone(), data["omitted"].clone()),
        (json!(16), json!(13))
    );
    assert_eq!(data["inversions"].as_array().unwrap().len(), 3);
    assert!(r["content"][0]["text"]
        .as_str()
        .unwrap()
        .ends_with("13 more omitted; raise limit to see them"));
}

#[test]
fn unreadable_input_is_a_tool_error() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let r = call("summarize_trace", json!({"path": dir})).unwrap();
    assert_eq!(r["isError"], true);
    assert!(r["content"][0]["text"]
        .as_str()
        .unwrap()
        .ends_with("not a regular file"));
    let r = call(
        "explain_inversion",
        json!({"path": fixture("inversion-bad.kev"), "index": 16}),
    )
    .unwrap();
    assert_eq!(r["isError"], true);
    assert!(r["content"][0]["text"]
        .as_str()
        .unwrap()
        .starts_with("index 16 out of range"));
}

#[test]
fn bad_arguments_are_protocol_errors() {
    let path = fixture("inversion-bad.kev");
    let bad = [
        ("summarize_trace", json!({})),
        (
            "summarize_trace",
            json!({"path": path, "pid": 1, "all": true}),
        ),
        (
            "summarize_trace",
            json!({"path": path, "min_inversion": "5 min"}),
        ),
        ("list_inversions", json!({"path": path, "limit": 0})),
        ("explain_inversion", json!({"path": path})),
        ("gate", json!({"traces": [], "baseline": path})),
        (
            "gate",
            json!({"traces": [path], "baseline": path, "max_regress": "lots"}),
        ),
    ];
    for (name, args) in bad {
        assert_eq!(
            call(name, args.clone()).unwrap_err().code,
            INVALID_PARAMS,
            "{name} {args}"
        );
    }
}

#[test]
fn gate_matches_the_cli_messages() {
    let fixed = Path::new(&fixture("inversion-fixed.kev")).to_path_buf();
    let fixed = load::summarize(&fixed, &Config::default()).unwrap();
    let base = ichnos_core::Baseline::new("test".into(), vec![], &[fixed]);
    let path = std::env::temp_dir().join(format!("ichnos-mcp-{}.json", std::process::id()));
    std::fs::write(&path, serde_json::to_string(&base).unwrap()).unwrap();
    let bad = fixture("inversion-bad.kev");
    let r = call("gate", json!({"traces": [bad], "baseline": path})).unwrap();
    std::fs::remove_file(&path).unwrap();
    let data = &r["structuredContent"];
    assert_eq!(data["passed"], false);
    assert_eq!(data["checks"].as_array().unwrap().len(), 8);
    let text = r["content"][0]["text"].as_str().unwrap();
    assert!(text.ends_with("gate: FAIL, 8 of 8 checks failed\n"));
    let r = call("gate", json!({"traces": [fixture("inversion-bad.kev")], "baseline": fixture("boot.traceprinter.txt")})).unwrap();
    assert_eq!(r["isError"], true);
    assert!(r["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("not an ichnos baseline"));
}
