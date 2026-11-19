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
//! out as events are read, and the analyser's findings follow at the end.

use crate::chrome::findings::Findings;
use crate::chrome::{ChromeMapper, Record};
use anyhow::{Context, Result};
use ichnos_core::{Analyzer, Config};
use ichnos_kev::SortedReader;
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, ErrorKind, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Returns the number of records written. The JSON goes to a temporary file
/// beside `output` and is renamed into place only once complete, so a failed
/// export leaves no half-written file and any earlier output untouched.
pub fn chrome(trace: &Path, output: &Path, config: &Config) -> Result<u64> {
    let shown = trace.display();
    let reader = SortedReader::from_path(trace).with_context(|| format!("{shown}: cannot read"))?;
    let (tmp, file) =
        create_temp(output).with_context(|| format!("{}: cannot create", output.display()))?;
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

/// A new file beside `output` that did not exist before: `create_new` refuses
/// any existing path, symlinks included, and the name carries the clock so
/// it is not guessable from the pid alone.
fn create_temp(output: &Path) -> std::io::Result<(OsString, File)> {
    let mut last = None;
    for attempt in 0..8u32 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let mut tmp = output.as_os_str().to_owned();
        tmp.push(format!(".{}-{nanos:x}-{attempt}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(file) => return Ok((tmp, file)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| ErrorKind::AlreadyExists.into()))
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
    let findings = match analyzer.finish(&header) {
        Ok(summary) => Findings {
            inversions: summary.inversions,
            ipc: summary.ipc_inversions,
            sem: summary.sem_stalls,
        },
        Err(err) => {
            let err = crate::load::with_hint(err);
            eprintln!("ichnos: warning: {shown}: no inversions track: {err}");
            Findings::default()
        }
    };
    out.write(mapper.finish(&findings))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_files_are_new_and_distinct() {
        let dir = std::env::temp_dir().join(format!("ichnos-temp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let output = dir.join("out.json");
        let (a, _) = create_temp(&output).unwrap();
        let (b, _) = create_temp(&output).unwrap();
        assert_ne!(a, b);
        assert!(!output.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
