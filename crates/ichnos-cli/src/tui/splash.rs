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

use super::logo::{Logo, Splash, Tone, FRAME_MS, TEXT};
use super::timeline::ORANGE;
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
const SHINE: Color = Color::Rgb(255, 178, 120);

/// The logo to play, or none when `--no-splash`, `ICHNOS_NO_SPLASH` or
/// `CI` is set or the terminal is smaller than the smallest logo.
pub fn logo(no_splash: bool) -> Option<Logo> {
    let set = |key| std::env::var(key).is_ok_and(|v| !v.is_empty() && v != "0");
    let off = no_splash || set("ICHNOS_NO_SPLASH") || set("CI");
    let (width, height) = terminal::size().ok()?;
    pick(off, width, height)
}

fn pick(off: bool, width: u16, height: u16) -> Option<Logo> {
    if off {
        return None;
    }
    Logo::fitting(width, height)
}

/// A key press or a click.
fn skips(event: &Event) -> bool {
    match event {
        Event::Key(key) => key.kind == KeyEventKind::Press,
        Event::Mouse(mouse) => matches!(mouse.kind, MouseEventKind::Down(_)),
        _ => false,
    }
}

/// Plays the start splash, then keeps the finished logo with a reading
/// line until `ready`.
pub fn intro(
    terminal: &mut DefaultTerminal,
    logo: &Logo,
    name: &str,
    ready: impl Fn() -> bool,
) -> Result<()> {
    let start = Instant::now();
    let mut skipped = false;
    loop {
        let frame = if skipped { u32::MAX } else { frames(start) };
        let splash = Splash::intro(logo, frame);
        let waiting = splash.finished();
        if waiting && ready() {
            return Ok(());
        }
        terminal.draw(|f| draw(f, &splash, name, waiting))?;
        if event::poll(FRAME)? && skips(&event::read()?) {
            skipped = true;
        }
    }
}

/// Plays the end splash; a key or click cuts it short.
pub fn outro(terminal: &mut DefaultTerminal, logo: &Logo, name: &str) -> Result<()> {
    let start = Instant::now();
    loop {
        let splash = Splash::outro(logo, frames(start));
        terminal.draw(|f| draw(f, &splash, name, false))?;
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

/// The logo centred with `ichnos` and `name` under it, and a reading line
/// when `waiting`. Cells off a shrunk screen are left out.
pub fn draw(frame: &mut Frame, splash: &Splash, name: &str, waiting: bool) {
    let area = frame.area();
    let logo = splash.logo;
    let left = area.x + area.width.saturating_sub(logo.width) / 2;
    let top = area.y + area.height.saturating_sub(logo.height + TEXT) / 2;
    let buffer = frame.buffer_mut();
    for cell in splash.cells() {
        let at = (left.saturating_add(cell.x), top.saturating_add(cell.y));
        if let Some(c) = buffer.cell_mut(at) {
            c.set_char(cell.ch).set_style(style(cell.tone));
        }
    }
    if !splash.titled() {
        return;
    }
    let dim = Style::new().fg(Color::DarkGray);
    let mut lines = vec![
        Line::styled("ichnos", Style::new().add_modifier(Modifier::BOLD)),
        Line::styled(clean(name), dim),
    ];
    if waiting {
        lines.push(Line::styled("reading trace...", dim));
    }
    let text = Rect::new(
        area.x,
        top.saturating_add(logo.height + 1),
        area.width,
        TEXT - 1,
    );
    frame.render_widget(Paragraph::new(lines).centered(), text.intersection(area));
}

fn style(tone: Tone) -> Style {
    match tone {
        Tone::Noise => Style::new().fg(Color::DarkGray),
        Tone::Plain => Style::new(),
        Tone::Bright => Style::new().fg(SHINE).add_modifier(Modifier::BOLD),
        Tone::Notch => Style::new().fg(ORANGE),
    }
}

#[cfg(test)]
#[path = "splash_tests.rs"]
mod tests;
