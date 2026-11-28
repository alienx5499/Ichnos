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

//! The start splash, the lit claw and the `ichnos` lettering, as plain
//! glyphs and colours on a grid: no terminal and no browser. The terminal
//! viewer and the playground's loader both draw what this lays out.

mod frame;
pub mod logo;
pub mod title;

pub use frame::{frame, Grid, Span};
use logo::{Logo, Splash, SIDE, TEXT};
use title::Title;

/// A colour as `0xrrggbb`.
pub type Rgb = u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub x: u16,
    pub y: u16,
    pub ch: char,
    /// `None` keeps the screen's own colour.
    pub color: Option<Rgb>,
    /// The cell background, `None` for the screen's own.
    pub bg: Option<Rgb>,
}

/// A `rrggbb` palette entry.
fn hex(text: &str) -> Option<Rgb> {
    u32::from_str_radix(text, 16)
        .ok()
        .filter(|&v| v <= 0xff_ffff)
}

/// The logo, and the lettering under it when both fit.
pub struct Art {
    pub logo: Logo,
    pub title: Option<Title>,
}

/// The largest logo with the lettering under it, else the largest logo
/// with the plain name; `None` when even the smallest logo does not fit.
pub fn pick(width: u16, height: u16) -> Option<Art> {
    let title = Title::load().filter(|t| t.width + 2 * SIDE <= width);
    let with_title = title
        .as_ref()
        .and_then(|t| Logo::fitting(width, height, below(Some(t))));
    let (logo, title) = match with_title {
        Some(logo) => (logo, title),
        None => (Logo::fitting(width, height, TEXT)?, None),
    };
    Some(Art { logo, title })
}

/// Rows under the logo: the lettering replaces the `ichnos` line.
pub fn below(title: Option<&Title>) -> u16 {
    title.map_or(TEXT, |t| TEXT - 1 + t.height)
}

/// A frame's cells on the screen, and the row the caption starts at once
/// the title shows.
pub struct Placed {
    pub cells: Vec<Cell>,
    pub caption: Option<u16>,
}

/// The logo centred on a `cols` x `rows` screen with the lettering under
/// it once the notch lights.
pub fn compose(splash: &Splash, title: Option<&Title>, cols: u16, rows: u16) -> Placed {
    let logo = splash.logo;
    let centre = |width: u16| cols.saturating_sub(width) / 2;
    let top = rows.saturating_sub(logo.height + below(title)) / 2;
    let mut cells = moved(splash.cells().iter(), (centre(logo.width), top));
    if !splash.titled() {
        return Placed {
            cells,
            caption: None,
        };
    }
    let mut y = top.saturating_add(logo.height + 1);
    if let Some(t) = title {
        cells.extend(moved(t.cells(splash.title_frame()), (centre(t.width), y)));
        y = y.saturating_add(t.height);
    }
    Placed {
        cells,
        caption: Some(y),
    }
}

/// `cells` offset by `(left, top)`.
fn moved<'a>(cells: impl Iterator<Item = &'a Cell>, (left, top): (u16, u16)) -> Vec<Cell> {
    cells
        .map(|c| Cell {
            x: left.saturating_add(c.x),
            y: top.saturating_add(c.y),
            ..*c
        })
        .collect()
}

#[cfg(test)]
mod tests;
