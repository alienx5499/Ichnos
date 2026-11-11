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

//! `ichnos mcp` as a client sees it: a session over the process's stdio.

use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn session_lists_the_bad_inversions_and_exits_cleanly() {
    let trace = format!(
        "{}/../../fixtures/inversion-bad.kev",
        env!("CARGO_MANIFEST_DIR")
    );
    let messages = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "test", "version": "0"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {
            "name": "list_inversions", "arguments": {"path": trace}}}),
    ];
    let mut child = Command::new(env!("CARGO_BIN_EXE_ichnos"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for m in &messages {
        writeln!(stdin, "{m}").unwrap();
    }
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");

    let replies: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(replies.len(), 3, "the notification gets no reply");
    for (reply, id) in replies.iter().zip(1..) {
        assert_eq!(reply["jsonrpc"], "2.0");
        assert_eq!(reply["id"], id);
        assert!(reply.get("error").is_none(), "{reply}");
    }
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(replies[0]["result"]["serverInfo"]["name"], "ichnos");
    assert_eq!(replies[1]["result"]["tools"].as_array().unwrap().len(), 4);

    let call = &replies[2]["result"];
    assert_eq!(call["isError"], false);
    let data = &call["structuredContent"];
    assert_eq!(data["total"], 16);
    assert_eq!(data["omitted"], 0);
    let inversions = data["inversions"].as_array().unwrap();
    assert_eq!(inversions.len(), 16);
    assert_eq!(inversions[0]["mutex"], "0x1ecbaf8af0");
    assert!(inversions[0]["sentence"]
        .as_str()
        .unwrap()
        .starts_with("tid 4 (prio 30) waited "));
    let echoed: Value = serde_json::from_str(call["content"][1]["text"].as_str().unwrap()).unwrap();
    assert_eq!(&echoed, data);
}
