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

//! One start-splash frame as rows of same-coloured runs, for screens that
//! draw text rather than cells.

use super::logo::{Splash, FRAME_MS};
use super::{compose, pick, Cell, Rgb};
use serde::Serialize;

/// Glyphs sharing one foreground and background.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Span {
    pub text: String,
    /// `None` keeps the screen's own colour.
    pub fg: Option<Rgb>,
    pub bg: Option<Rgb>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Grid {
    pub cols: u16,
    pub rows: u16,
    /// Each row's runs, left to right, `cols` glyphs in all.
    pub lines: Vec<Vec<Span>>,
}

impl Grid {
    /// Each row's glyphs without colour.
    pub fn text(&self) -> Vec<String> {
        let row = |spans: &Vec<Span>| spans.iter().map(|s| s.text.as_str()).collect();
        self.lines.iter().map(row).collect()
    }
}

/// The start splash `elapsed_ms` in, laid out as the terminal lays it out
/// on a `cols` x `rows` screen, with the paw fill picked by `seed`. Past
/// its end it holds the finished logo. `None` when the smallest logo does
/// not fit.
pub fn frame(elapsed_ms: u64, cols: u16, rows: u16, seed: u64) -> Option<Grid> {
    let art = pick(cols, rows)?;
    let logo = art.logo.seeded(seed);
    let at = u32::try_from(elapsed_ms / FRAME_MS).unwrap_or(u32::MAX);
    let placed = compose(&Splash::intro(&logo, at), art.title.as_ref(), cols, rows);
    Some(raster(&placed.cells, cols, rows))
}

type Slot = (char, Option<Rgb>, Option<Rgb>);

/// `cells` set on a blank grid; later cells win and cells off it are left out.
fn raster(cells: &[Cell], cols: u16, rows: u16) -> Grid {
    let mut grid: Vec<Vec<Slot>> = vec![vec![(' ', None, None); cols.into()]; rows.into()];
    for c in cells {
        let row = grid.get_mut(usize::from(c.y));
        if let Some(slot) = row.and_then(|r| r.get_mut(usize::from(c.x))) {
            *slot = (c.ch, c.color, c.bg);
        }
    }
    let lines = grid.iter().map(|row| runs(row)).collect();
    Grid { cols, rows, lines }
}

/// Neighbouring slots of the same colours joined into one span.
fn runs(row: &[Slot]) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    for &(ch, fg, bg) in row {
        match spans.last_mut() {
            Some(s) if s.fg == fg && s.bg == bg => s.text.push(ch),
            _ => spans.push(Span {
                text: ch.to_string(),
                fg,
                bg,
            }),
        }
    }
    spans
}
