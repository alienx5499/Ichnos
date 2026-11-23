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

//! The `ichnos` lettering under the logo, wiping in left to right while
//! the notch lights, without a terminal.
//!
//! `logo/title.txt` holds `width height`, the palette as hex, then the
//! glyph rows, the foreground rows and the background rows, each colour row
//! a palette index per cell or `.` for none.

use super::logo::{Cell, INTRO, TITLE_AT};
use ratatui::style::Color;

const DATA: &str = include_str!("logo/title.txt");

/// Frames the wipe takes: from the notch lighting to the logo's last frame.
pub const REVEAL: u32 = INTRO - TITLE_AT;

pub struct Title {
    pub width: u16,
    pub height: u16,
    /// The non-blank cells, row by row.
    cells: Vec<Cell>,
}

fn hex(text: &str) -> Option<Color> {
    let v = u32::from_str_radix(text, 16).ok()?;
    Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// One colour row's entries; `None` where a cell has no colour.
fn colours(row: &str, palette: &[Color]) -> Option<Vec<Option<Color>>> {
    row.chars()
        .map(|c| match c {
            '.' => Some(None),
            d => palette.get(d.to_digit(10)? as usize).copied().map(Some),
        })
        .collect()
}

impl Title {
    /// Decodes `data`; `None` when it is malformed.
    fn decode(data: &str) -> Option<Self> {
        let mut lines = data.lines();
        let mut size = lines.next()?.split(' ').map(str::parse::<u16>);
        let (width, height) = (size.next()?.ok()?, size.next()?.ok()?);
        let palette = lines
            .next()?
            .split(' ')
            .map(hex)
            .collect::<Option<Vec<_>>>()?;
        let rows: Vec<&str> = lines.collect();
        let h = usize::from(height);
        if width == 0 || rows.len() != 3 * h {
            return None;
        }
        let mut cells = Vec::new();
        for y in 0..h {
            let glyphs: Vec<char> = rows[y].chars().collect();
            let fg = colours(rows[h + y], &palette)?;
            let bg = colours(rows[2 * h + y], &palette)?;
            if [glyphs.len(), fg.len(), bg.len()] != [usize::from(width); 3] {
                return None;
            }
            for (x, ((&ch, color), bg)) in glyphs.iter().zip(fg).zip(bg).enumerate() {
                if ch != ' ' || bg.is_some() {
                    let (x, y) = (x as u16, y as u16);
                    cells.push(Cell {
                        x,
                        y,
                        ch,
                        color,
                        bg,
                    });
                }
            }
        }
        Some(Self {
            width,
            height,
            cells,
        })
    }

    pub fn load() -> Option<Self> {
        Self::decode(DATA)
    }

    /// The cells shown `frame` frames into the wipe: the columns sweep in
    /// left to right over `REVEAL` frames.
    pub fn cells(&self, frame: u32) -> impl Iterator<Item = &Cell> {
        let shown = u32::from(self.width) * (frame.min(REVEAL - 1) + 1) / REVEAL;
        self.cells.iter().filter(move |c| u32::from(c.x) < shown)
    }
}

#[cfg(test)]
#[path = "title_tests.rs"]
mod tests;
