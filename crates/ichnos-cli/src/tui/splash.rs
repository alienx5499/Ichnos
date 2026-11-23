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

//! The logo drawn in at start and out at exit; any key or click skips it.

use super::logo::{Cell, Logo, Splash, FRAME_MS, INTRO, SIDE, TEXT};
use super::title::Title;
use crate::doc::clean;
use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyEventKind, MouseEventKind};
use ratatui::crossterm::terminal;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use ratatui::{DefaultTerminal, Frame};
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_millis(FRAME_MS);
/// Frames the finished logo stays before the viewer opens, about 0.4 s,
/// so the last of the lettering is seen.
const HOLD: u32 = 12;

/// The logo, and the lettering under it when both fit.
pub struct Art {
    pub logo: Logo,
    pub title: Option<Title>,
}

/// The art to play, or none when `--no-splash`, `ICHNOS_NO_SPLASH` or
/// `CI` is set or the terminal is smaller than the smallest logo.
pub fn art(no_splash: bool) -> Option<Art> {
    let set = |key| std::env::var(key).is_ok_and(|v| !v.is_empty() && v != "0");
    let off = no_splash || set("ICHNOS_NO_SPLASH") || set("CI");
    let (width, height) = terminal::size().ok()?;
    pick(off, width, height)
}

/// The largest logo with the lettering under it, else the largest logo
/// with the plain name.
fn pick(off: bool, width: u16, height: u16) -> Option<Art> {
    if off {
        return None;
    }
    let title = Title::load().filter(|t| t.width + 2 * SIDE <= width);
    let with_title = title
        .as_ref()
        .and_then(|t| Logo::fitting(width, height, below(Some(t))));
    let (logo, title) = match with_title {
        Some(logo) => (logo, title),
        None => (Logo::fitting(width, height, TEXT)?, None),
    };
    Some(Art {
        logo: logo.scrambled(),
        title,
    })
}

/// Rows under the logo: the lettering replaces the `ichnos` line.
fn below(title: Option<&Title>) -> u16 {
    title.map_or(TEXT, |t| TEXT - 1 + t.height)
}

/// A key press or a click.
fn skips(event: &Event) -> bool {
    match event {
        Event::Key(key) => key.kind == KeyEventKind::Press,
        Event::Mouse(mouse) => matches!(mouse.kind, MouseEventKind::Down(_)),
        _ => false,
    }
}

/// Plays the start splash, holds the finished logo for `HOLD` frames, then
/// keeps it with a reading line until `ready`.
pub fn intro(
    terminal: &mut DefaultTerminal,
    art: &Art,
    name: &str,
    ready: impl Fn() -> bool,
) -> Result<()> {
    let start = Instant::now();
    let mut skipped = false;
    loop {
        let frame = if skipped { u32::MAX } else { frames(start) };
        let splash = Splash::intro(&art.logo, frame);
        let waiting = frame >= INTRO - 1 + HOLD;
        if waiting && ready() {
            return Ok(());
        }
        let title = art.title.as_ref();
        terminal.draw(|f| draw(f, &splash, title, name, waiting))?;
        if event::poll(FRAME)? && skips(&event::read()?) {
            skipped = true;
        }
    }
}

/// Plays the end splash; a key or click cuts it short.
pub fn outro(terminal: &mut DefaultTerminal, art: &Art, name: &str) -> Result<()> {
    let start = Instant::now();
    let title = art.title.as_ref();
    loop {
        let splash = Splash::outro(&art.logo, frames(start));
        terminal.draw(|f| draw(f, &splash, title, name, false))?;
        if splash.finished() || (event::poll(FRAME)? && skips(&event::read()?)) {
            return Ok(());
        }
    }
}

/// Frames since `start`, so a slow terminal drops frames instead of
/// stretching the splash.
fn frames(start: Instant) -> u32 {
    u32::try_from(start.elapsed().as_millis() / u128::from(FRAME_MS)).unwrap_or(u32::MAX)
}

/// The logo centred with the lettering (or `ichnos`) and `name` under it,
/// and a reading line when `waiting`.
pub fn draw(frame: &mut Frame, splash: &Splash, title: Option<&Title>, name: &str, waiting: bool) {
    let area = frame.area();
    let logo = splash.logo;
    let centre = |width: u16| area.x + area.width.saturating_sub(width) / 2;
    let top = area.y + area.height.saturating_sub(logo.height + below(title)) / 2;
    paint(frame, (centre(logo.width), top), &splash.cells());
    if !splash.titled() {
        return;
    }
    let mut y = top.saturating_add(logo.height + 1);
    if let Some(t) = title {
        let cells: Vec<Cell> = t.cells(splash.title_frame()).copied().collect();
        paint(frame, (centre(t.width), y), &cells);
        y = y.saturating_add(t.height);
    }
    caption(frame, y, name, waiting, title.is_none());
}

/// Sets `cells` offset by `origin`; cells off a shrunk screen are left out.
fn paint(frame: &mut Frame, (left, top): (u16, u16), cells: &[Cell]) {
    let buffer = frame.buffer_mut();
    for cell in cells {
        let at = (left.saturating_add(cell.x), top.saturating_add(cell.y));
        if let Some(c) = buffer.cell_mut(at) {
            c.set_char(cell.ch).set_style(style(cell));
        }
    }
}

/// `ichnos` when `word` (the lettering spells it otherwise), `name` and,
/// when `waiting`, a reading line, centred from row `y`.
fn caption(frame: &mut Frame, y: u16, name: &str, waiting: bool, word: bool) {
    let area = frame.area();
    let dim = Style::new().fg(Color::DarkGray);
    let bold = Style::new().add_modifier(Modifier::BOLD);
    let mut lines: Vec<Line> = word
        .then(|| Line::styled("ichnos", bold))
        .into_iter()
        .collect();
    lines.push(Line::styled(clean(name), dim));
    if waiting {
        lines.push(Line::styled("reading trace...", dim));
    }
    let text = Rect::new(area.x, y, area.width, TEXT - 1);
    frame.render_widget(Paragraph::new(lines).centered(), text.intersection(area));
}

fn style(cell: &Cell) -> Style {
    let style = cell.color.map_or_else(Style::new, |c| Style::new().fg(c));
    cell.bg.map_or(style, |c| style.bg(c))
}

#[cfg(test)]
#[path = "splash_tests.rs"]
mod tests;
