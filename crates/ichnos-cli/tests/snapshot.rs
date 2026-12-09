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

//! Every committed capture through every output: the report, the JSON
//! summary, the inversion lines, the Perfetto export, the gate and the MCP
//! explanation, each pinned by a hash of its exact bytes. An analysis change
//! that moves a single byte fails here; a deliberate one updates the table.

use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const FIXTURES: [&str; 6] = [
    "boot",
    "inversion-bad",
    "inversion-fixed",
    "inversion-ipc-bad",
    "inversion-ipc-fixed",
    "inversion-sem",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Stdout, stderr and the exit code, run from the repository root with
/// relative paths so the bytes do not depend on where the checkout lives.
fn ichnos(args: &[&str], stdin: Option<&str>) -> Vec<u8> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ichnos"))
        .args(args)
        .current_dir(root())
        .env_remove("GITHUB_ACTIONS")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(stdin.unwrap_or("").as_bytes()).unwrap();
    drop(input);
    let out = child.wait_with_output().unwrap();
    let mut bytes = out.stdout;
    bytes.extend(out.stderr);
    bytes.extend(format!("{:?}", out.status.code()).bytes());
    bytes
}

/// FNV-1a: stable across Rust versions and platforms, unlike `DefaultHasher`.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn explain(trace: &str) -> String {
    let call = |id, name, arguments| {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": arguments}})
    };
    let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "test", "version": "0"}}});
    let messages = [
        init,
        call(2, "list_inversions", json!({"path": trace, "all": true})),
        call(
            3,
            "explain_inversion",
            json!({"path": trace, "index": 0, "all": true}),
        ),
    ];
    messages.iter().map(|m| format!("{m}\n")).collect()
}

fn outputs(name: &str) -> Vec<(&'static str, Vec<u8>)> {
    let trace = format!("fixtures/{name}.kev");
    let export = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("snap-{name}.json"));
    let export_arg = export.display().to_string();
    ichnos(&["export", &trace, "--all", "-o", &export_arg], None);
    let baseline = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("snap-baseline.json");
    let baseline = baseline.display().to_string();
    ichnos(
        &["baseline", "fixtures/inversion-fixed.kev", "-o", &baseline],
        None,
    );
    let gate = [
        "gate",
        &trace,
        "--baseline",
        &baseline,
        "--fail-on-inversion",
    ];
    vec![
        ("report", ichnos(&["report", &trace], None)),
        (
            "report-md",
            ichnos(&["report", &trace, "--format", "md"], None),
        ),
        (
            "json-all",
            ichnos(&["report", &trace, "--all", "--format", "json"], None),
        ),
        (
            "inversions-all",
            ichnos(&["inversions", &trace, "--all"], None),
        ),
        ("export-all", std::fs::read(&export).unwrap()),
        ("gate", ichnos(&gate, None)),
        ("mcp-explain", ichnos(&["mcp"], Some(&explain(&trace)))),
    ]
}

#[test]
fn every_output_on_every_capture_is_unchanged() {
    let mut table = String::new();
    for name in FIXTURES {
        for (what, bytes) in outputs(name) {
            table += &format!("{name} {what} {:016x}\n", fnv(&bytes));
        }
    }
    assert_eq!(table, EXPECTED, "\nnew table:\n{table}");
}

const EXPECTED: &str = "\
boot report 24dca8db892d875b\n\
boot report-md 24dca8db892d875b\n\
boot json-all 166175792c774967\n\
boot inversions-all 26f1d8b76363f908\n\
boot export-all 4781907618ac4efd\n\
boot gate 24dca8db892d875b\n\
boot mcp-explain bddfef3adee82196\n\
inversion-bad report b0e32c7db3baa1e9\n\
inversion-bad report-md 481220da71df0248\n\
inversion-bad json-all ee01da8ecef4e39d\n\
inversion-bad inversions-all 626d1e36001969a5\n\
inversion-bad export-all ea40f390f7ae3194\n\
inversion-bad gate a9c49848e74b7a4f\n\
inversion-bad mcp-explain 4e6640c3280aa3c2\n\
inversion-fixed report 543b3877b73cebf9\n\
inversion-fixed report-md c3679e41e0972dd7\n\
inversion-fixed json-all 2ac1d31941cfec7a\n\
inversion-fixed inversions-all 26f1d8b76363f908\n\
inversion-fixed export-all b287d6510b5ba51a\n\
inversion-fixed gate 4a0bcac59aed4907\n\
inversion-fixed mcp-explain bddfef3adee82196\n\
inversion-ipc-bad report 933c5b5ca66483ee\n\
inversion-ipc-bad report-md 552caf43f7f1f28e\n\
inversion-ipc-bad json-all cf8e390bfc9c71c0\n\
inversion-ipc-bad inversions-all 95dff999d535a83b\n\
inversion-ipc-bad export-all f9dea79d5001aa23\n\
inversion-ipc-bad gate d211d613fad262f0\n\
inversion-ipc-bad mcp-explain 1211fc21c75f8677\n\
inversion-ipc-fixed report ff8f71cd61d0da2b\n\
inversion-ipc-fixed report-md ce33bc038f00f8a2\n\
inversion-ipc-fixed json-all 444915197298558e\n\
inversion-ipc-fixed inversions-all 26f1d8b76363f908\n\
inversion-ipc-fixed export-all 18625d54182b79f5\n\
inversion-ipc-fixed gate 7e0a5ac56a69d58d\n\
inversion-ipc-fixed mcp-explain bddfef3adee82196\n\
inversion-sem report b5fd5da63d35b32e\n\
inversion-sem report-md 309b51920c8e9b64\n\
inversion-sem json-all ae861764530ed439\n\
inversion-sem inversions-all 38beb5f8e594b561\n\
inversion-sem export-all 521b755e69d1d8ce\n\
inversion-sem gate 1f11a21237796254\n\
inversion-sem mcp-explain 5ecdebd5fd41f655\n";
