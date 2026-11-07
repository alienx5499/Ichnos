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

//! Arbitrary bytes through the sorted reader and the analyser, as the CLI
//! runs them, except that bad events are skipped to reach deeper states.
#![no_main]

use ichnos_core::{Analyzer, Config, Scope};
use ichnos_kev::SortedReader;
use libfuzzer_sys::fuzz_target;
use std::io::Cursor;

fuzz_target!(|data: &[u8]| {
    let Ok(reader) = SortedReader::open(|| Ok(Cursor::new(data))) else {
        return;
    };
    let header = reader.header().clone();
    let mut analyzer = Analyzer::new(Config::new(Scope::All, 0));
    reader.flatten().for_each(|e| analyzer.push(&e));
    let _ = analyzer.finish(&header);
});
