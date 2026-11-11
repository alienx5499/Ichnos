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

//! `ichnos mcp`: a Model Context Protocol server on stdin and stdout.
//! JSON-RPC 2.0, one message per line. Only protocol messages go to stdout,
//! all built by serde_json, so trace text cannot break the framing.

mod explain;
mod schema;
mod tools;

use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::io::{BufRead, Write};

const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;

/// A JSON-RPC error: a code and a message for the client.
#[derive(Debug, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Answers each line of `input` on `output` until end of input.
pub fn serve(mut input: impl BufRead, mut output: impl Write) -> Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line).context("stdin")? == 0 {
            return Ok(());
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        if let Some(reply) = handle(&line) {
            writeln!(output, "{reply}").context("stdout")?;
            output.flush().context("stdout")?;
        }
    }
}

/// The reply to one message, or `None` for a notification.
pub fn handle(line: &[u8]) -> Option<Value> {
    let msg: Value = match serde_json::from_slice(line) {
        Ok(v) => v,
        Err(e) => {
            return Some(error(
                Value::Null,
                RpcError::new(PARSE_ERROR, e.to_string()),
            ))
        }
    };
    let id = msg.get("id").cloned();
    let valid_id = id.as_ref().map_or(true, |i| i.is_string() || i.is_number());
    let method = msg.get("method").and_then(Value::as_str);
    let (Some(method), true, true) = (method, msg["jsonrpc"] == "2.0", valid_id) else {
        let id = id.filter(|_| valid_id).unwrap_or(Value::Null);
        return Some(error(
            id,
            RpcError::new(INVALID_REQUEST, "not a JSON-RPC 2.0 request"),
        ));
    };
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    // A message without an id is a notification: never answered.
    let id = id?;
    Some(match dispatch(method, &params) {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(e) => error(id, e),
    })
}

fn dispatch(method: &str, params: &Value) -> Result<Value, RpcError> {
    match method {
        "initialize" => Ok(initialize(params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": schema::list() })),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| RpcError::new(INVALID_PARAMS, "tools/call needs a tool name"))?;
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            tools::call(name, args)
        }
        other => Err(RpcError::new(
            METHOD_NOT_FOUND,
            format!("unknown method {other:?}"),
        )),
    }
}

/// Echoes the client's protocol version when supported, else offers the newest.
fn initialize(params: &Value) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = PROTOCOL_VERSIONS
        .into_iter()
        .find(|v| Some(*v) == asked)
        .unwrap_or(PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": "ichnos", "version": env!("CARGO_PKG_VERSION") },
        "instructions": "Every number about a trace comes from these tools. Quote them; do not estimate or invent timings, threads or priorities.",
    })
}

fn error(id: Value, e: RpcError) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": e.code, "message": e.message}})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(line: &str) -> Value {
        handle(line.as_bytes()).expect("a reply")
    }

    #[test]
    fn initialize_echoes_a_supported_version() {
        let r = reply(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
        );
        assert_eq!(r["id"], 1);
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(r["result"]["serverInfo"]["name"], "ichnos");
        assert!(r["result"]["capabilities"]["tools"].is_object());
        let r = reply(
            r#"{"jsonrpc":"2.0","id":"a","method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#,
        );
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
    }

    #[test]
    fn notifications_get_no_reply() {
        assert_eq!(
            handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#),
            None
        );
        assert_eq!(handle(br#"{"jsonrpc":"2.0","method":"no/such"}"#), None);
    }

    #[test]
    fn error_codes() {
        assert_eq!(reply("{not json")["error"]["code"], PARSE_ERROR);
        assert_eq!(reply("{not json")["id"], Value::Null);
        let bad = [
            r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#,
            r#"{"id":1,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":1}"#,
            r#"{"jsonrpc":"2.0","id":{},"method":"ping"}"#,
        ];
        for line in bad {
            assert_eq!(reply(line)["error"]["code"], INVALID_REQUEST, "{line}");
        }
        let r = reply(r#"{"jsonrpc":"2.0","id":2,"method":"nope"}"#);
        assert_eq!(
            (r["id"].clone(), r["error"]["code"].clone()),
            (json!(2), json!(METHOD_NOT_FOUND))
        );
        let r = reply(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{}}"#);
        assert_eq!(r["error"]["code"], INVALID_PARAMS);
        let r = reply(r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"rm"}}"#);
        assert_eq!(r["error"]["code"], INVALID_PARAMS);
    }

    #[test]
    fn ping_and_tools_list() {
        assert_eq!(
            reply(r#"{"jsonrpc":"2.0","id":5,"method":"ping"}"#)["result"],
            json!({})
        );
        let r = reply(r#"{"jsonrpc":"2.0","id":6,"method":"tools/list"}"#);
        let names: Vec<&str> = r["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "summarize_trace",
                "list_inversions",
                "explain_inversion",
                "gate"
            ]
        );
    }

    #[test]
    fn serve_skips_blank_lines_and_stops_at_eof() {
        let input = b"\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n\n";
        let mut out = Vec::new();
        serve(&input[..], &mut out).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "{\"id\":1,\"jsonrpc\":\"2.0\",\"result\":{}}\n"
        );
    }
}
