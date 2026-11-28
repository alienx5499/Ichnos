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

//! Splash frames as glyph grids.

use super::logo::{FRAME_MS, INTRO, TITLE_AT};
use super::*;

const ORANGE: Rgb = 0xe8662a;

#[test]
fn a_seed_always_gives_the_same_frame() {
    for (cols, rows) in [(70, 28), (97, 35)] {
        for t in [0, 200, 600, 5_000] {
            assert_eq!(frame(t, cols, rows, 7), frame(t, cols, rows, 7));
        }
    }
    let last = |seed| frame(5_000, 97, 35, seed).unwrap().text();
    assert_ne!(last(7), last(8), "another seed, another fill");
}

#[test]
fn every_row_spans_the_grid_and_the_end_holds() {
    let grid = frame(u64::from(INTRO) * FRAME_MS, 97, 35, 1).unwrap();
    assert_eq!(grid.lines.len(), 35);
    assert!(grid.text().iter().all(|r| r.chars().count() == 97));
    assert_eq!(
        Some(grid),
        frame(60_000, 97, 35, 1),
        "past the end it holds"
    );
}

#[test]
fn the_lettering_and_the_orange_notch_show_once_the_notch_lights() {
    let lit = |t: u64| {
        let grid = frame(t, 70, 28, 3).unwrap();
        let spans = grid.lines.into_iter().flatten();
        spans
            .filter(|s| s.bg.is_some() || s.fg == Some(ORANGE))
            .count()
    };
    assert_eq!(lit(u64::from(TITLE_AT - 1) * FRAME_MS), 0);
    assert!(lit(u64::from(INTRO) * FRAME_MS) > 10);
}

#[test]
fn the_web_sizes_fit_with_the_lettering_and_a_tiny_grid_fits_nothing() {
    let width = |cols, rows| pick(cols, rows).map(|a| (a.logo.width, a.title.is_some()));
    assert_eq!(width(70, 28), Some((66, true)));
    assert_eq!(width(97, 35), Some((93, true)));
    assert!(frame(0, 40, 10, 0).is_none());
}
