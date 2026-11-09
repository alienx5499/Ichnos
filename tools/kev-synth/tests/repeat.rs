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

use ichnos_core::{Analyzer, Config};
use ichnos_kev::SortedReader;
use kev_synth::{count, parse_size, Source};
use std::path::{Path, PathBuf};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/inversion-bad.kev")
}

fn inversions(path: &Path) -> usize {
    let reader = SortedReader::from_path(path).unwrap();
    let header = reader.header().clone();
    let mut analyzer = Analyzer::new(Config::default());
    for event in reader {
        analyzer.push(&event.unwrap());
    }
    analyzer.finish(&header).unwrap().inversions.len()
}

#[test]
fn three_repeats_triple_events_and_inversions() {
    let source = Source::load(&fixture()).unwrap();
    let out = std::env::temp_dir().join(format!("kev-synth-{}.kev", std::process::id()));
    source
        .write(3, std::fs::File::create(&out).unwrap())
        .unwrap();
    let len = std::fs::metadata(&out).unwrap().len();
    let (events, last) = count(SortedReader::from_path(&out).unwrap()).unwrap();
    let (single, found) = (inversions(&fixture()), inversions(&out));
    std::fs::remove_file(&out).unwrap();

    assert_eq!(len, source.prefix_len() + 3 * source.body_len());
    assert_eq!(events, 3 * source.events);
    assert_eq!(last, source.last_cycles(3));
    assert_eq!(single, 16);
    assert_eq!(found, 3 * 16);
}

#[test]
fn sizes_round_up_to_whole_repeats() {
    assert_eq!(parse_size("2G"), Some(2 << 30));
    assert_eq!(parse_size("757K"), Some(757 << 10));
    assert_eq!(parse_size("100"), Some(100));
    assert_eq!(parse_size("G"), None);
    let source = Source::load(&fixture()).unwrap();
    assert_eq!(source.repeats_for(0), 1);
    assert_eq!(
        source.repeats_for(source.prefix_len() + source.body_len() + 1),
        2
    );
}
