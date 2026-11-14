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

//! Handlers for the four tools over the same load, report
//! and gate code the CLI runs. Bad arguments are protocol errors; a trace
//! that cannot be read is a tool result with `isError`.

use super::explain;
use super::schema::{DEFAULT_LIMIT, MAX_LIMIT};
use super::{RpcError, INVALID_PARAMS};
use crate::{doc, gate, load, report, units};
use anyhow::{bail, Result};
use ichnos_core::{Config, GateOptions, Scope, Status, Summary};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct ScopeArgs {
    pid: Option<u32>,
    #[serde(default)]
    all: bool,
    min_inversion: Option<String>,
}

impl ScopeArgs {
    fn config(&self) -> Result<Config, RpcError> {
        let scope = match (self.pid, self.all) {
            (Some(_), true) => return Err(invalid("pid and all cannot be used together")),
            (Some(pid), false) => Scope::Pid(pid),
            (None, true) => Scope::All,
            (None, false) => Scope::RunMarker,
        };
        let min = self.min_inversion.as_deref().unwrap_or("0");
        Ok(Config {
            scope,
            min_inversion_ns: units::parse_duration(min).map_err(invalid)?,
        })
    }
}

#[derive(Deserialize)]
struct TraceArgs {
    path: PathBuf,
    #[serde(flatten)]
    scope: ScopeArgs,
    limit: Option<usize>,
    index: Option<usize>,
}

#[derive(Deserialize)]
struct GateArgs {
    traces: Vec<PathBuf>,
    baseline: PathBuf,
    max_regress: Option<String>,
    #[serde(default)]
    fail_on_inversion: bool,
    #[serde(flatten)]
    scope: ScopeArgs,
}

/// Runs one tool. `Err` is a protocol error; a failed run is `Ok` with `isError`.
pub fn call(name: &str, args: Value) -> Result<Value, RpcError> {
    let ran = match name {
        "gate" => {
            let a: GateArgs = parse(args)?;
            let options = GateOptions {
                max_regress: units::parse_percent(a.max_regress.as_deref().unwrap_or("20%"))
                    .map_err(invalid)?,
                fail_on_inversion: a.fail_on_inversion,
            };
            if a.traces.is_empty() {
                return Err(invalid("traces needs at least one path"));
            }
            run_gate(&a.traces, &a.baseline, &options, &a.scope.config()?)
        }
        "summarize_trace" | "list_inversions" | "explain_inversion" => {
            let a: TraceArgs = parse(args)?;
            let config = a.scope.config()?;
            match name {
                "summarize_trace" => summarize(&a.path, &config),
                "list_inversions" => {
                    let limit = a.limit.unwrap_or(DEFAULT_LIMIT);
                    if !(1..=MAX_LIMIT).contains(&limit) {
                        return Err(invalid(format!("limit must be 1 to {MAX_LIMIT}")));
                    }
                    inversions(&a.path, &config, limit)
                }
                _ => {
                    let index = a.index.ok_or_else(|| invalid("index is required"))?;
                    explain(&a.path, &config, index)
                }
            }
        }
        other => return Err(invalid(format!("unknown tool {other:?}"))),
    };
    Ok(match ran {
        Ok((text, data)) => json!({
            "content": [{"type": "text", "text": text}, {"type": "text", "text": data.to_string()}],
            "structuredContent": data,
            "isError": false,
        }),
        Err(err) => json!({
            "content": [{"type": "text", "text": crate::message(&err)}],
            "isError": true,
        }),
    })
}

type Ran = Result<(String, Value)>;

fn summarize(path: &Path, config: &Config) -> Ran {
    let mut s = read(path, config)?;
    let text = doc::text(&report::report(path, &s));
    let mut omitted = json!({
        "inversions": s.inversions.len().saturating_sub(DEFAULT_LIMIT),
        "boosts": s.boosts.len().saturating_sub(DEFAULT_LIMIT),
        "threads": s.threads.len().saturating_sub(DEFAULT_LIMIT),
    });
    if !s.ipc_inversions.is_empty() {
        omitted["ipc_inversions"] = json!(s.ipc_inversions.len().saturating_sub(DEFAULT_LIMIT));
    }
    s.inversions.truncate(DEFAULT_LIMIT);
    s.boosts.truncate(DEFAULT_LIMIT);
    s.threads.truncate(DEFAULT_LIMIT);
    s.ipc_inversions.truncate(DEFAULT_LIMIT);
    Ok((text, json!({"summary": s, "omitted": omitted})))
}

fn inversions(path: &Path, config: &Config, limit: usize) -> Ran {
    let s = read(path, config)?;
    let entries: Vec<Value> = (0..s.inversions.len().min(limit))
        .map(|i| explain::facts(&s, i))
        .collect();
    let omitted = s.inversions.len() - entries.len();
    let mut text: Vec<String> = entries
        .iter()
        .map(|e| format!("#{} {}", e["index"], e["sentence"].as_str().unwrap_or("")))
        .collect();
    text.insert(0, format!("{} priority inversion(s)", s.inversions.len()));
    if omitted > 0 {
        text.push(format!("{omitted} more omitted; raise limit to see them"));
    }
    let mut data = json!({"total": s.inversions.len(), "omitted": omitted, "inversions": entries});
    // message-passing inversions come after, only when the trace has some
    if !s.ipc_inversions.is_empty() {
        let shown = &s.ipc_inversions[..s.ipc_inversions.len().min(limit)];
        text.push(format!(
            "{} message-passing inversion(s); first {} in ipc_inversions",
            s.ipc_inversions.len(),
            shown.len()
        ));
        data["ipc_total"] = json!(s.ipc_inversions.len());
        data["ipc_inversions"] = json!(shown);
    }
    Ok((text.join("\n"), data))
}

fn explain(path: &Path, config: &Config, index: usize) -> Ran {
    let s = read(path, config)?;
    if index >= s.inversions.len() {
        bail!(
            "index {index} out of range: the trace has {} priority inversion(s)",
            s.inversions.len()
        );
    }
    let data = explain::explain(&s, index);
    let text = [&data["facts"]["sentence"], &data["boost"]["finding"]]
        .into_iter()
        .chain(data["remedies"].as_array().into_iter().flatten())
        .chain(data["unknown"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    Ok((text, data))
}

fn run_gate(traces: &[PathBuf], baseline: &Path, options: &GateOptions, config: &Config) -> Ran {
    for path in traces.iter().map(PathBuf::as_path).chain([baseline]) {
        file(path)?;
    }
    let base = load::baseline(baseline)?;
    let summaries = load::summarize_all(traces, config)?;
    let checks = gate::lines(&ichnos_core::gate(&base, &summaries, options));
    let rows: Vec<Value> = checks
        .iter()
        .map(|c| {
            let status = match c.status {
                Status::Pass => "pass",
                Status::Fail => "fail",
                Status::Skip => "skip",
            };
            json!({"check": c.name, "status": status, "message": c.message})
        })
        .collect();
    let passed = !checks.iter().any(gate::Line::failed);
    let text = gate::text(&checks, traces.len());
    Ok((text, json!({"passed": passed, "checks": rows})))
}

fn read(path: &Path, config: &Config) -> Result<Summary> {
    file(path)?;
    load::summarize(path, config)
}

/// Refuses directories and devices before reading: a FIFO would block the server.
fn file(path: &Path) -> Result<()> {
    match std::fs::metadata(path) {
        Ok(m) if m.is_file() => Ok(()),
        Ok(_) => bail!("{}: not a regular file", path.display()),
        Err(e) => bail!("{}: {e}", path.display()),
    }
}

fn parse<T: serde::de::DeserializeOwned>(args: Value) -> Result<T, RpcError> {
    serde_json::from_value(args).map_err(|e| invalid(format!("invalid arguments: {e}")))
}

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(INVALID_PARAMS, message)
}

#[cfg(test)]
#[path = "tools_tests.rs"]
mod tests;
