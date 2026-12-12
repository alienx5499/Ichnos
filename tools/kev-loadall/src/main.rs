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

//! `kev-loadall <trace.kev>`: the load-everything counterpart to the streaming
//! `ichnos report`. Reads the file into memory, parses every event into a
//! `Vec`, then runs the same analysis. Exists only to measure peak memory.
#![forbid(unsafe_code)]

use ichnos_core::{analyze, Config};
use ichnos_kev::SortedReader;
use std::io::Cursor;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path] = args.as_slice() else {
        eprintln!("usage: kev-loadall <trace.kev>");
        return ExitCode::from(2);
    };
    match run(path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("kev-loadall: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(path: &str) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let reader =
        SortedReader::open(|| Ok(Cursor::new(bytes.as_slice()))).map_err(|e| e.to_string())?;
    let header = reader.header().clone();
    let events = reader
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let summary = analyze(&header, events, &Config::default()).map_err(|e| e.to_string())?;
    println!(
        "events {} inversions {}",
        summary.trace.events,
        summary.inversions.len()
    );
    Ok(())
}
