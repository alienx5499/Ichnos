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

//! The tools' names, descriptions and input schemas for `tools/list`.

use serde_json::{json, Value};

/// Default and largest number of inversions in one reply.
pub const DEFAULT_LIMIT: usize = 50;
pub const MAX_LIMIT: usize = 500;

pub fn list() -> Value {
    let scope = json!({
        "pid": {"type": "integer", "minimum": 0, "description": "Analyse this process instead of the one that wrote the run-start marker."},
        "all": {"type": "boolean", "description": "Analyse all processes. Not with pid."},
        "min_inversion": {"type": "string", "description": "Ignore inversions shorter than this, e.g. 100us or 2ms; a bare number is nanoseconds."},
    });
    let path = json!({"type": "string", "description": "A QNX tracelogger .kev file, absolute or relative to the server's working directory."});
    let with = |extra: Value, required: &[&str]| {
        let mut props = scope.clone();
        props["path"] = path.clone();
        props
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!({"type": "object", "properties": props, "required": required})
    };
    json!([
        {
            "name": "summarize_trace",
            "description": "Summarise one QNX trace: system, process, priority inversions, priority inheritance boosts, marker latency and worst sync waits. Returns the ichnos summary as JSON (lists capped at 50 entries) plus the text report.",
            "inputSchema": with(json!({}), &["path"]),
        },
        {
            "name": "list_inversions",
            "description": "List the priority inversions in one QNX trace, one entry per inversion with times, mutex, threads, priorities, CPU and a plain-English sentence written by ichnos, then any message-passing inversions and semaphore stalls; each entry has a kind (mutex, ipc or sem). Index 0 is the first mutex inversion in time.",
            "inputSchema": with(json!({"limit": {"type": "integer", "minimum": 1, "maximum": MAX_LIMIT, "description": "Most inversions to return (default 50)."}}), &["path"]),
        },
        {
            "name": "explain_inversion",
            "description": "Facts about one priority inversion (by its index from list_inversions), whether priority inheritance boosted the owner, standard remedies, and what the trace cannot tell.",
            "inputSchema": with(json!({"index": {"type": "integer", "minimum": 0, "description": "Index from list_inversions, starting at 0."}}), &["path", "index"]),
        },
        {
            "name": "gate",
            "description": "Compare candidate traces with a baseline JSON file written by `ichnos baseline`, as `ichnos gate` does. Returns pass, fail or skip per check with the same messages.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "traces": {"type": "array", "items": {"type": "string"}, "minItems": 1, "description": "Candidate .kev files."},
                    "baseline": {"type": "string", "description": "Baseline JSON file."},
                    "max_regress": {"type": "string", "description": "Allowed growth of each metric's median over the baseline median, e.g. 20% (the default)."},
                    "fail_on_inversion": {"type": "boolean", "description": "Fail when any candidate trace has a priority inversion."},
                    "pid": scope["pid"], "all": scope["all"], "min_inversion": scope["min_inversion"],
                },
                "required": ["traces", "baseline"],
            },
        },
    ])
}
