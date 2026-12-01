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

//! `kev-synth <source.kev> <size> <out.kev>`: writes a synthetic trace of at
//! least `size` bytes, then reads it back to check it.
#![forbid(unsafe_code)]

use ichnos_kev::SortedReader;
use kev_synth::{count, parse_size, Source};
use std::fs::File;
use std::io::{self, BufWriter};
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [src, size, out] = args.as_slice() else {
        eprintln!("usage: kev-synth <source.kev> <size, e.g. 2G> <out.kev>");
        return ExitCode::from(2);
    };
    let Some(size) = parse_size(size) else {
        eprintln!("kev-synth: bad size {size:?}");
        return ExitCode::from(2);
    };
    match run(Path::new(src), size, Path::new(out)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("kev-synth: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(src: &Path, size: u64, out: &Path) -> io::Result<()> {
    let source = Source::load(src)?;
    let repeats = source.repeats_for(size);
    let file = File::create(out)?;
    source.write(repeats, BufWriter::with_capacity(1 << 20, file))?;
    let bytes = std::fs::metadata(out)?.len();
    println!(
        "wrote {bytes} bytes: {repeats} repeats of {}",
        src.display()
    );
    let (events, last) = count(SortedReader::from_path(out).map_err(io::Error::other)?)?;
    let expected = repeats * source.events;
    if events != expected || last != source.last_cycles(repeats) {
        return Err(io::Error::other(format!(
            "read back {events} events ending at {last}, expected {expected} ending at {}",
            source.last_cycles(repeats)
        )));
    }
    println!(
        "verified: {events} events = {repeats} x {}, time monotonic per CPU",
        source.events
    );
    Ok(())
}
