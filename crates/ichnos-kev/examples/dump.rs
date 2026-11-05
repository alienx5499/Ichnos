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

//! Prints a `.kev` file in time order, one line per event, like `traceprinter`.
//!
//! cargo run --example dump -- fixtures/boot.kev

use ichnos_kev::SortedReader;
use std::io::{self, BufWriter, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: dump <file.kev>");
        return ExitCode::FAILURE;
    };
    match dump(&path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("dump: {err}");
            ExitCode::FAILURE
        }
    }
}

fn dump(path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let reader = SortedReader::from_path(path)?;
    let mut out = BufWriter::new(io::stdout().lock());
    writeln!(out, " -- HEADER FILE INFORMATION -- ")?;
    for (key, value) in &reader.header().fields {
        writeln!(out, "{:>22}:: {value}", format!("TRACE_{key}"))?;
    }
    writeln!(out, " -- KERNEL EVENTS -- ")?;
    for event in reader {
        match event {
            Ok(event) => writeln!(out, "{event}")?,
            Err(err) => writeln!(out, "error: {err}")?,
        }
    }
    out.flush()?;
    Ok(())
}
