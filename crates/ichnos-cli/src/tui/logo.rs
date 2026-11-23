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

//! The logo as pre-rendered frames: which cell shows what at each frame,
//! without a terminal.
//!
//! Each `.frames` file holds one logo size: a text header (`width height
//! intro outro`, the glyph alphabet with blank first, the palette as hex),
//! then every frame's cells row by row as runs of three bytes: count,
//! glyph index, colour index (0 for the terminal's own colour).

use ratatui::style::Color;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;

/// Largest first.
const SIZES: [&[u8]; 3] = [
    include_bytes!("logo/large.frames"),
    include_bytes!("logo/medium.frames"),
    include_bytes!("logo/small.frames"),
];

pub const FRAME_MS: u64 = 33;
/// The start splash in frames, about 0.9 s.
pub const INTRO: u32 = 27;
/// The end splash in frames, about 0.4 s.
pub const OUTRO: u32 = 12;
/// The start frame the notch lights up at; the title shows from then on.
pub const TITLE_AT: u32 = 16;
/// End frames the title stays for.
const OUT_TITLE: u32 = 4;
/// Rows under the logo: a gap, `ichnos`, the file name, `reading trace...`.
pub const TEXT: u16 = 4;
/// Free columns each side and rows above and below.
pub const SIDE: u16 = 2;
const END: u16 = 1;

pub struct Logo {
    pub width: u16,
    pub height: u16,
    /// The start frames then the end ones, each `width * height` cells of
    /// glyph and colour, `None` for the terminal's own colour.
    frames: Vec<Vec<(char, Option<Color>)>>,
    /// Picks each fill glyph's stand-in, new every run; `None` keeps the
    /// rendered glyphs.
    fill: Option<RandomState>,
}

/// Fill glyphs and others of about the same ink, so a swap keeps the
/// relief's shading; edges, blocks and rails are never swapped.
fn pool(ch: char) -> Option<&'static [char]> {
    Some(match ch {
        '@' => &['@', '&', '$', '8', 'B', 'W'],
        '#' => &['#', 'H', '0', 'N', 'X'],
        '%' => &['%', '*', 'x', 'o', '='],
        '+' => &['+', '=', '~', '*'],
        ':' => &[':', ';', ','],
        '·' => &['·', '.', ','],
        _ => return None,
    })
}

/// The header's three lines and the run bytes after them.
fn split(data: &[u8]) -> Option<([&str; 3], &[u8])> {
    let mut rest = data;
    let mut line = || {
        let end = rest.iter().position(|&b| b == b'\n')?;
        let text = std::str::from_utf8(&rest[..end]).ok()?;
        rest = &rest[end + 1..];
        Some(text)
    };
    let head = [line()?, line()?, line()?];
    Some((head, rest))
}

/// Width and height from the first header line.
fn size(head: &str) -> Option<(u16, u16)> {
    let mut numbers = head.split(' ').map(str::parse::<u16>);
    Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
}

/// A `rrggbb` palette entry.
pub(super) fn hex(text: &str) -> Option<Color> {
    let v = u32::from_str_radix(text, 16).ok()?;
    Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

impl Logo {
    /// Decodes one `.frames` file; `None` when it is malformed.
    fn decode(data: &[u8]) -> Option<Self> {
        let ([head, glyphs, palette], runs) = split(data)?;
        let (width, height) = size(head)?;
        let glyphs: Vec<char> = glyphs.chars().collect();
        let palette = palette.split(' ').map(hex).collect::<Option<Vec<_>>>()?;
        let cells = usize::from(width) * usize::from(height);
        let mut all = Vec::with_capacity(cells * (INTRO + OUTRO) as usize);
        for run in runs.chunks(3) {
            let &[count, glyph, colour] = run else {
                return None;
            };
            let ch = *glyphs.get(usize::from(glyph))?;
            let colour = match colour {
                0 => None,
                k => Some(*palette.get(usize::from(k) - 1)?),
            };
            all.extend(std::iter::repeat((ch, colour)).take(usize::from(count)));
        }
        if cells == 0 || all.len() != cells * (INTRO + OUTRO) as usize {
            return None;
        }
        let frames = all.chunks(cells).map(<[_]>::to_vec).collect();
        Some(Self {
            width,
            height,
            frames,
            fill: None,
        })
    }

    /// The same logo with its fill glyphs swapped for random ones of the
    /// same ink, fixed per cell so nothing flickers.
    pub fn scrambled(self) -> Self {
        Self {
            fill: Some(RandomState::new()),
            ..self
        }
    }

    /// The glyph cell `i` shows in place of `ch`.
    fn glyph(&self, i: usize, ch: char) -> char {
        match (&self.fill, pool(ch)) {
            (Some(state), Some(pool)) => pool[state.hash_one(i) as usize % pool.len()],
            _ => ch,
        }
    }

    /// The largest logo that fits a `width` x `height` terminal with
    /// `below` rows of text under it and a margin; only that one is decoded.
    pub fn fitting(width: u16, height: u16, below: u16) -> Option<Self> {
        let fits = |data: &&&[u8]| {
            split(data)
                .and_then(|([head, ..], _)| size(head))
                .is_some_and(|(w, h)| w + 2 * SIDE <= width && h + below + 2 * END <= height)
        };
        SIZES.iter().find(fits).and_then(|data| Self::decode(data))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub x: u16,
    pub y: u16,
    pub ch: char,
    /// `None` keeps the terminal's own colour.
    pub color: Option<Color>,
    /// The cell background, `None` for the terminal's own.
    pub bg: Option<Color>,
}

/// One frame of the start splash, or of the end one when `outro`.
pub struct Splash<'a> {
    pub logo: &'a Logo,
    frame: u32,
    outro: bool,
}

impl<'a> Splash<'a> {
    /// Frames past the end show the finished logo.
    pub fn intro(logo: &'a Logo, frame: u32) -> Self {
        let frame = frame.min(INTRO - 1);
        Self {
            logo,
            frame,
            outro: false,
        }
    }

    pub fn outro(logo: &'a Logo, frame: u32) -> Self {
        let frame = frame.min(OUTRO - 1);
        Self {
            logo,
            frame,
            outro: true,
        }
    }

    pub fn finished(&self) -> bool {
        self.frame + 1 == if self.outro { OUTRO } else { INTRO }
    }

    /// `ichnos` and the file name show once the notch lights, until the
    /// end splash starts to dim.
    pub fn titled(&self) -> bool {
        if self.outro {
            self.frame < OUT_TITLE
        } else {
            self.frame >= TITLE_AT
        }
    }

    /// Frames into the title's wipe; the end splash shows it whole.
    pub fn title_frame(&self) -> u32 {
        if self.outro {
            u32::MAX
        } else {
            self.frame.saturating_sub(TITLE_AT)
        }
    }

    /// The non-blank cells of this frame, row by row.
    pub fn cells(&self) -> Vec<Cell> {
        let at = self.frame + if self.outro { INTRO } else { 0 };
        let width = usize::from(self.logo.width);
        let frame = &self.logo.frames[at as usize];
        let shown = frame.iter().enumerate().filter(|(_, c)| c.0 != ' ');
        shown
            .map(|(i, &(ch, color))| Cell {
                x: (i % width) as u16,
                y: (i / width) as u16,
                ch: self.logo.glyph(i, ch),
                color,
                bg: None,
            })
            .collect()
    }
}
