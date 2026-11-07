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

//! Arbitrary bytes through both readers: every event is drained and printed,
//! and nothing may panic, hang or allocate without bound.
#![no_main]

use ichnos_kev::{KevReader, SortedReader};
use libfuzzer_sys::fuzz_target;
use std::io::Cursor;

fuzz_target!(|data: &[u8]| {
    if let Ok(reader) = KevReader::new(data) {
        reader.for_each(|e| drop(e.map(|e| e.to_string())));
    }
    if let Ok(reader) = SortedReader::open(|| Ok(Cursor::new(data))) {
        reader.for_each(|e| drop(e.map(|e| e.to_string())));
    }
});
