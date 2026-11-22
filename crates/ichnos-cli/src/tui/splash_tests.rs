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

//! Splash frames on a test backend.

use super::*;
use crate::tui::logo::{INTRO, OUTRO};
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyEventState, KeyModifiers, MouseButton, MouseEvent,
};
use ratatui::Terminal;

fn medium() -> Logo {
    Logo::fitting(100, 30).unwrap()
}

fn render(splash: &Splash, waiting: bool) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|f| draw(f, splash, "inversion-bad.kev", waiting))
        .unwrap();
    terminal.backend().buffer().clone()
}

fn text(buffer: &Buffer) -> String {
    let row = |y| {
        (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol())
            .collect::<String>()
    };
    (0..buffer.area.height).map(|y| row(y) + "\n").collect()
}

/// Non-blank cells on screen.
fn inked(buffer: &Buffer) -> usize {
    buffer.content.iter().filter(|c| c.symbol() != " ").count()
}

#[test]
fn the_largest_logo_that_fits_is_picked() {
    let size = |w, h| Logo::fitting(w, h).map(|l| (l.width, l.height));
    assert_eq!(size(200, 50), Some((152, 36)));
    assert_eq!(size(100, 30), Some((93, 23)));
    assert_eq!(size(80, 24), Some((66, 16)));
    assert_eq!(size(60, 15), None);
    // --no-splash, ICHNOS_NO_SPLASH or CI: no logo on any terminal
    assert!(pick(true, 200, 50).is_none());
    assert!(pick(false, 200, 50).is_some());
}

#[test]
fn the_outline_draws_in_then_the_logo_and_name_show() {
    let logo = medium();
    let early = render(&Splash::intro(&logo, 2), false);
    let last = render(&Splash::intro(&logo, INTRO - 1), false);
    let out = text(&last);
    assert!(
        inked(&early) > 0 && inked(&early) * 3 < inked(&last),
        "{}",
        text(&early)
    );
    assert!(!text(&early).contains("ichnos"));
    assert!(
        out.contains("ichnos") && out.contains("inversion-bad.kev"),
        "{out}"
    );
    assert!(!out.contains("reading trace"));
    // the three lines draw first: the far left of each is in early on
    let early = text(&early);
    let left: Vec<String> = early.lines().map(|l| l.chars().take(8).collect()).collect();
    assert!(
        left.iter().any(|l| l.contains('─') || l.contains('│')),
        "{left:?}"
    );
}

#[test]
fn the_notch_ends_orange_and_new_cells_flicker() {
    let logo = medium();
    let last = Splash::intro(&logo, INTRO - 1);
    let notch: Vec<_> = last
        .cells()
        .into_iter()
        .filter(|c| c.tone == Tone::Notch)
        .collect();
    assert_eq!(notch.len(), 33);
    let buffer = render(&last, false);
    let orange = buffer.content.iter().filter(|c| c.fg == ORANGE).count();
    assert_eq!(orange, 33);
    // the last frame is plain: no noise, the shimmer has passed
    assert!(last
        .cells()
        .iter()
        .all(|c| matches!(c.tone, Tone::Plain | Tone::Notch)));
    let noisy = (0..INTRO).flat_map(|f| Splash::intro(&logo, f).cells());
    assert!(noisy.clone().any(|c| c.tone == Tone::Noise));
    assert!(noisy.clone().any(|c| c.tone == Tone::Bright));
    // no notch before the outline is done
    assert!(Splash::intro(&logo, 10)
        .cells()
        .iter()
        .all(|c| c.tone != Tone::Notch));
}

#[test]
fn a_key_or_click_skips_to_the_finished_logo() {
    let key = |kind| {
        Event::Key(KeyEvent {
            code: KeyCode::Char('x'),
            modifiers: KeyModifiers::NONE,
            kind,
            state: KeyEventState::NONE,
        })
    };
    let mouse = |kind| {
        Event::Mouse(MouseEvent {
            kind,
            column: 1,
            row: 1,
            modifiers: KeyModifiers::NONE,
        })
    };
    assert!(skips(&key(KeyEventKind::Press)));
    assert!(skips(&mouse(MouseEventKind::Down(MouseButton::Left))));
    assert!(!skips(&key(KeyEventKind::Release)));
    assert!(!skips(&mouse(MouseEventKind::Moved)));
    assert!(!skips(&Event::FocusGained));
    // intro skips by jumping to frame u32::MAX
    let logo = medium();
    let skipped = Splash::intro(&logo, u32::MAX);
    assert!(skipped.finished());
    assert_eq!(skipped.cells(), Splash::intro(&logo, INTRO - 1).cells());
    let waiting = text(&render(&skipped, true));
    assert!(waiting.contains("reading trace..."), "{waiting}");
}

#[test]
fn the_end_erases_right_to_left() {
    let logo = medium();
    let full = Splash::intro(&logo, INTRO - 1).cells().len();
    let first = Splash::outro(&logo, 0).cells();
    assert_eq!(first.len(), full);
    assert!(first.iter().all(|c| c.tone != Tone::Noise));
    let half = Splash::outro(&logo, OUTRO / 2 + 2).cells();
    assert!(!half.is_empty() && half.len() < full);
    assert!(half.iter().all(|c| c.x < logo.width * 3 / 4));
    let gone = Splash::outro(&logo, OUTRO - 1);
    assert!(gone.finished() && gone.cells().is_empty());
    assert_eq!(inked(&render(&gone, false)), 0);
}

#[test]
fn final_frame_snapshot() {
    let logo = medium();
    let out = text(&render(&Splash::intro(&logo, INTRO - 1), false));
    println!("{out}");
    let lines: Vec<&str> = out.lines().collect();
    // centred: 3 or 4 free columns each side, the name two rows under it
    assert!(lines.iter().all(|l| l.chars().take(3).all(|c| c == ' ')));
    let name = lines
        .iter()
        .position(|l| l.contains("inversion-bad.kev"))
        .unwrap();
    assert_eq!(lines[name - 1].trim(), "ichnos");
}
