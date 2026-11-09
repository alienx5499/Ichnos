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

//! Writes a trace as a Chrome trace JSON array in one pass: records stream
//! out as events are read, and the analyser's inversions follow at the end.

use crate::chrome::{ChromeMapper, Record};
use anyhow::{Context, Result};
use ichnos_core::{Analyzer, Config};
use ichnos_kev::SortedReader;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

/// Returns the number of records written. The JSON goes to a temporary file
/// beside `output` and is renamed into place only once complete, so a failed
/// export leaves no half-written file and any earlier output untouched.
pub fn chrome(trace: &Path, output: &Path, config: &Config) -> Result<u64> {
    let shown = trace.display();
    let reader = SortedReader::from_path(trace).with_context(|| format!("{shown}: cannot read"))?;
    let mut tmp = output.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let file =
        File::create(&tmp).with_context(|| format!("{}: cannot create", output.display()))?;
    let result = write(reader, file, trace, output, config).and_then(|n| {
        std::fs::rename(&tmp, output)
            .with_context(|| format!("{}: cannot write", output.display()))?;
        Ok(n)
    });
    if result.is_err() {
        // best effort: the export error is the one worth reporting
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn write(
    reader: SortedReader<File>,
    file: File,
    trace: &Path,
    output: &Path,
    config: &Config,
) -> Result<u64> {
    let shown = trace.display();
    let header = reader.header().clone();
    let mut out = Records {
        writer: BufWriter::new(file),
        count: 0,
    };
    let mut analyzer = Analyzer::new(*config);
    let mut mapper = ChromeMapper::default();
    let mut batch = Vec::new();
    for event in reader {
        let event = event.with_context(|| format!("{shown}: corrupt trace"))?;
        analyzer.push(&event);
        mapper.push(&event, &mut batch);
        out.write(batch.drain(..))?;
    }
    // a trace without a run marker still exports; only its inversions are missing
    let inversions = match analyzer.finish(&header) {
        Ok(summary) => summary.inversions,
        Err(err) => {
            eprintln!("ichnos: warning: {shown}: no inversions track: {err}");
            Vec::new()
        }
    };
    out.write(mapper.finish(&inversions))?;
    out.writer
        .write_all(if out.count == 0 { b"[]\n" } else { b"\n]\n" })?;
    out.writer
        .flush()
        .with_context(|| format!("{}: cannot write", output.display()))?;
    Ok(out.count)
}

struct Records {
    writer: BufWriter<File>,
    count: u64,
}

impl Records {
    fn write(&mut self, records: impl IntoIterator<Item = Record>) -> Result<()> {
        for record in records {
            self.writer
                .write_all(if self.count == 0 { b"[\n" } else { b",\n" })?;
            serde_json::to_writer(&mut self.writer, &record)?;
            self.count += 1;
        }
        Ok(())
    }
}
