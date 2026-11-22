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

//! The logo grids and the splash as frames: which cell shows what at each
//! frame, without a terminal.

use std::f32::consts::{FRAC_PI_2, TAU};

/// Largest first; each with its mask, `#` marking the orange notch.
const GRIDS: [(&str, &str); 3] = [
    (
        include_str!("logo/large.txt"),
        include_str!("logo/large_notch.txt"),
    ),
    (
        include_str!("logo/medium.txt"),
        include_str!("logo/medium_notch.txt"),
    ),
    (
        include_str!("logo/small.txt"),
        include_str!("logo/small_notch.txt"),
    ),
];

pub const FRAME_MS: u64 = 33;
/// Frames over which the outline cells appear: lines, then footprint.
const DRAW: u32 = 14;
/// Frames a new cell shows noise before its glyph.
const NOISE_FRAMES: u32 = 2;
const NOTCH_AT: u32 = DRAW + NOISE_FRAMES;
const NOTCH: u32 = 3;
const SHIMMER_AT: u32 = NOTCH_AT + NOTCH;
const SHIMMER: u32 = 8;
/// The start splash in frames, about 0.9 s.
pub const INTRO: u32 = SHIMMER_AT + SHIMMER;
const OUT_SHIMMER: u32 = 4;
/// The end splash in frames, about 0.4 s.
pub const OUTRO: u32 = 12;
/// Half the width of the shimmer band, in columns.
const BAND: i32 = 6;
const NOISE: [char; 10] = ['╱', '╲', '─', '│', '+', '*', '#', '%', '=', '~'];
/// Rows under the logo: a gap, `ichnos`, the file name, `reading trace...`.
pub const TEXT: u16 = 4;
/// Free columns each side and rows above and below.
const SIDE: u16 = 2;
const END: u16 = 1;

pub struct Logo {
    pub width: u16,
    pub height: u16,
    /// Outline cells `(x, y, glyph)` in draw order.
    outline: Vec<(u16, u16, char)>,
    /// How many of `outline` belong to the three lines.
    lines: usize,
    /// Notch cells, left to right.
    notch: Vec<(u16, u16)>,
}

impl Logo {
    fn parse(grid: &str, mask: &str) -> Self {
        let (mut outline, mut notch) = (Vec::new(), Vec::new());
        let masks = mask.lines().chain(std::iter::repeat(""));
        for ((y, row), mask) in (0u16..).zip(grid.lines()).zip(masks) {
            let mask: Vec<char> = mask.chars().collect();
            for (x, ch) in (0u16..).zip(row.chars()) {
                if mask.get(usize::from(x)) == Some(&'#') {
                    notch.push((x, y));
                } else if ch != ' ' {
                    outline.push((x, y, ch));
                }
            }
        }
        let width = grid.lines().map(|l| l.chars().count()).max().unwrap_or(0) as u16;
        let height = grid.lines().count() as u16;
        notch.sort_unstable();
        let (outline, lines) = draw_order(outline, width);
        Self {
            width,
            height,
            outline,
            lines,
            notch,
        }
    }

    /// The largest logo that fits a `width` x `height` terminal with its
    /// text and a margin.
    pub fn fitting(width: u16, height: u16) -> Option<Self> {
        GRIDS
            .iter()
            .map(|(grid, mask)| Self::parse(grid, mask))
            .find(|l| l.width + 2 * SIDE <= width && l.height + TEXT + 2 * END <= height)
    }

    /// The frame outline cell `i` appears at: the lines in the first half
    /// of `DRAW`, the footprint in the second.
    fn reveal(&self, i: usize) -> u32 {
        let half = DRAW as usize / 2;
        let foot = self.outline.len() - self.lines;
        let at = match i.checked_sub(self.lines) {
            None => i * half / self.lines.max(1),
            Some(j) => half + j * half / foot.max(1),
        };
        at as u32
    }
}

/// The three lines left to right, then the footprint clockwise from the
/// top around its centre. Line cells are those on rows mostly made of `─`
/// and outside the footprint's columns.
fn draw_order(cells: Vec<(u16, u16, char)>, width: u16) -> (Vec<(u16, u16, char)>, usize) {
    let dashes = |y| cells.iter().filter(|c| c.1 == y && c.2 == '─').count();
    let bottom = cells.iter().map(|c| c.1).max().unwrap_or(0);
    let line_rows: Vec<u16> = (0..=bottom)
        .filter(|&y| dashes(y) * 4 >= usize::from(width))
        .collect();
    let off_line = cells.iter().filter(|c| !line_rows.contains(&c.1));
    let (left, right) = off_line.fold((u16::MAX, 0), |(l, r), c| (l.min(c.0), r.max(c.0)));
    let (mut order, mut foot): (Vec<_>, Vec<_>) = cells
        .into_iter()
        .partition(|c| line_rows.contains(&c.1) && (c.0 < left || c.0 > right));
    order.sort_unstable_by_key(|c| (c.0, c.1));
    let n = foot.len().max(1) as f32;
    let cx = foot.iter().map(|c| f32::from(c.0)).sum::<f32>() / n;
    let cy = foot.iter().map(|c| f32::from(c.1)).sum::<f32>() / n;
    // rows are twice as tall as columns; y grows down, so this runs clockwise
    let angle =
        |c: &(u16, u16, char)| ((f32::from(c.1) - cy) * 2.0).atan2(f32::from(c.0) - cx) + FRAC_PI_2;
    foot.sort_by(|a, b| {
        angle(a)
            .rem_euclid(TAU)
            .total_cmp(&angle(b).rem_euclid(TAU))
    });
    let lines = order.len();
    order.extend(foot);
    (order, lines)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// A cell just drawn, showing a random glyph.
    Noise,
    Plain,
    /// Under the shimmer band.
    Bright,
    Notch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub x: u16,
    pub y: u16,
    pub ch: char,
    pub tone: Tone,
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

    /// `ichnos` and the file name show once the outline is drawn, until it
    /// starts to erase.
    pub fn titled(&self) -> bool {
        if self.outro {
            self.frame < OUT_SHIMMER
        } else {
            self.frame >= NOTCH_AT
        }
    }

    /// The cells showing at this frame, outline then notch.
    pub fn cells(&self) -> Vec<Cell> {
        let f = self.frame;
        let band = self.band();
        let outline = self.logo.outline.iter().enumerate();
        let outline = outline.filter_map(|(i, &(x, y, ch))| {
            // the end splash starts from the finished logo
            let start = if self.outro { 0 } else { self.logo.reveal(i) };
            if f < start || self.erased(x) {
                return None;
            }
            let (ch, tone) = if !self.outro && f < start + NOISE_FRAMES {
                (NOISE[(i * 7 + f as usize * 3) % NOISE.len()], Tone::Noise)
            } else if band.is_some_and(|b| (i32::from(x) + 2 * i32::from(y) - b).abs() < BAND) {
                (ch, Tone::Bright)
            } else {
                (ch, Tone::Plain)
            };
            Some(Cell { x, y, ch, tone })
        });
        let notch = self
            .logo
            .notch
            .iter()
            .filter(|c| self.filled(c.0) && !self.erased(c.0));
        let notch = notch.map(|&(x, y)| Cell {
            x,
            y,
            ch: '█',
            tone: Tone::Notch,
        });
        outline.chain(notch).collect()
    }

    /// Where the shimmer band is along `x + 2y`, while it runs: forward in
    /// the start splash, back in the end one.
    fn band(&self) -> Option<i32> {
        let (step, steps) = if self.outro {
            (
                OUT_SHIMMER.checked_sub(self.frame).filter(|s| *s > 0)?,
                OUT_SHIMMER + 1,
            )
        } else {
            (self.frame.checked_sub(SHIMMER_AT)? + 1, SHIMMER)
        };
        let span = i32::from(self.logo.width) + 2 * i32::from(self.logo.height) + 2 * BAND;
        Some(-BAND + step as i32 * span / steps as i32)
    }

    /// The notch fills left to right over `NOTCH` frames.
    fn filled(&self, x: u16) -> bool {
        let Some(&(first, _)) = self.logo.notch.first() else {
            return false;
        };
        let last = self.logo.notch.last().map_or(first, |c| c.0);
        let Some(step) = self.frame.checked_sub(NOTCH_AT).filter(|_| !self.outro) else {
            return self.outro;
        };
        let columns = u32::from(last - first + 1);
        u32::from(x - first) < (step + 1) * columns / NOTCH
    }

    /// The end splash erases right to left after its shimmer.
    fn erased(&self, x: u16) -> bool {
        let Some(step) = self.frame.checked_sub(OUT_SHIMMER).filter(|_| self.outro) else {
            return false;
        };
        let left = OUTRO - 1 - OUT_SHIMMER - step;
        u32::from(x) >= u32::from(self.logo.width) * left / (OUTRO - 1 - OUT_SHIMMER)
    }
}
