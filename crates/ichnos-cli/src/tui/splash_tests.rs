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
use crate::tui::timeline::ORANGE;
use ichnos_report::splash::logo::{INTRO, OUTRO, TITLE_AT};
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyEventState, KeyModifiers, MouseButton, MouseEvent,
};
use ratatui::Terminal;

fn medium() -> Logo {
    Logo::fitting(100, 30, TEXT).unwrap()
}

fn render(splash: &Splash, waiting: bool) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|f| draw(f, splash, None, "inversion-bad.kev", waiting))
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
    let size = |w, h| Logo::fitting(w, h, TEXT).map(|l| (l.width, l.height));
    assert_eq!(size(200, 50), Some((152, 36)));
    assert_eq!(size(100, 30), Some((93, 23)));
    assert_eq!(size(80, 24), Some((66, 16)));
    assert_eq!(size(60, 15), None);
    // --no-splash, ICHNOS_NO_SPLASH or CI: no logo on any terminal
    assert!(pick(true, 200, 50).is_none());
    assert!(pick(false, 200, 50).is_some());
}

#[test]
fn the_claw_rises_in_then_the_logo_and_name_show() {
    let logo = medium();
    let early = render(&Splash::intro(&logo, 6), false);
    let last = render(&Splash::intro(&logo, INTRO - 1), false);
    let out = text(&last);
    // the light has only reached the left: a few cells, all on the left
    assert!(
        inked(&early) > 0 && inked(&early) * 3 < inked(&last),
        "{}",
        text(&early)
    );
    let right = |b: &Buffer| {
        (60..100)
            .flat_map(|x| (0..30).map(move |y| (x, y)))
            .filter(|&p| b[p].symbol() != " ")
            .count()
    };
    assert_eq!(right(&early), 0, "{}", text(&early));
    assert!(!text(&early).contains("ichnos"));
    assert!(
        out.contains("ichnos") && out.contains("inversion-bad.kev"),
        "{out}"
    );
    assert!(!out.contains("reading trace"));
    // the lines are drawn in from the left first
    assert!(text(&early).contains('━'), "{}", text(&early));
}

#[test]
fn the_final_claw_is_filled_with_an_orange_notch() {
    let logo = medium();
    let last = Splash::intro(&logo, INTRO - 1);
    let buffer = render(&last, false);
    let orange = buffer.content.iter().filter(|c| c.fg == ORANGE).count();
    assert_eq!(orange, 33);
    // a filled footprint, not an outline: dense glyphs inside it
    let dense = last
        .cells()
        .iter()
        .filter(|c| matches!(c.ch, '#' | '@' | '%'))
        .count();
    assert!(dense > 200, "{dense}");
    // the notch lights up last: steel until frame 16, glowing to full orange by 19
    let lit = |f| {
        render(&Splash::intro(&logo, f), false)
            .content
            .iter()
            .any(|c| c.fg == ORANGE)
    };
    assert!(!lit(15) && lit(19));
    // every coloured cell is drawn in the claw palette; blanks keep the terminal's own
    assert!(last.cells().iter().all(|c| c.color.is_some()));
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
fn the_end_dims_right_to_left() {
    let logo = medium();
    let full = Splash::intro(&logo, INTRO - 1).cells().len();
    let first = Splash::outro(&logo, 0).cells();
    assert_eq!(first.len(), full);
    let half = Splash::outro(&logo, OUTRO / 2 + 2).cells();
    assert!(!half.is_empty() && half.len() < full);
    assert!(half.iter().all(|c| c.x < logo.width * 3 / 4));
    let gone = Splash::outro(&logo, OUTRO - 1);
    assert!(gone.finished() && gone.cells().is_empty());
    assert_eq!(inked(&render(&gone, false)), 0);
}

#[test]
fn every_size_decodes_all_its_frames() {
    for (w, h) in [(200, 50), (100, 30), (80, 24)] {
        let logo = Logo::fitting(w, h, TEXT).unwrap();
        let last = Splash::intro(&logo, INTRO - 1).cells();
        assert!(last.iter().all(|c| c.x < logo.width && c.y < logo.height));
        assert!(last.iter().any(|c| c.color.map(color) == Some(ORANGE)));
    }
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

#[test]
fn the_lettering_goes_under_the_largest_logo_that_still_fits() {
    let size = |w, h| pick(false, w, h).map(|a| (a.logo.width, a.title.is_some()));
    assert_eq!(size(200, 50), Some((152, true)));
    assert_eq!(size(108, 36), Some((93, true)));
    assert_eq!(size(108, 32), Some((66, true)));
    // too short for the small logo and the lettering: the plain name
    assert_eq!(size(80, 24), Some((66, false)));
}

#[test]
fn the_lettering_wipes_in_under_the_logo_with_the_file_name() {
    let art = pick(false, 108, 32).unwrap();
    let screen = |frame| {
        let mut terminal = Terminal::new(TestBackend::new(108, 32)).unwrap();
        let splash = Splash::intro(&art.logo, frame);
        terminal
            .draw(|f| draw(f, &splash, art.title.as_ref(), "inversion-bad.kev", true))
            .unwrap();
        terminal.backend().buffer().clone()
    };
    let painted = |b: &Buffer| b.content.iter().filter(|c| c.bg != Color::Reset).count();
    assert_eq!(
        painted(&screen(TITLE_AT - 1)),
        0,
        "no lettering before the notch"
    );
    let last = screen(INTRO - 1);
    assert!(
        painted(&last) > 50,
        "the lettering keeps its background colours"
    );
    let out = text(&last);
    assert!(out.contains("inversion-bad.kev") && out.contains("reading trace..."));
    assert!(
        !out.contains("ichnos"),
        "the lettering spells the name, no second word"
    );
}

#[test]
fn each_run_fills_the_paw_with_new_glyphs_but_keeps_its_shape() {
    let shape = |cells: &[Cell]| {
        cells
            .iter()
            .map(|c| (c.x, c.y, c.color))
            .collect::<Vec<_>>()
    };
    let glyphs = |cells: &[Cell]| cells.iter().map(|c| c.ch).collect::<String>();
    let plain = medium();
    let runs: Vec<Logo> = (0..4).map(|_| medium().scrambled()).collect();
    let base = Splash::intro(&plain, INTRO - 1).cells();
    let firsts: Vec<Vec<Cell>> = runs
        .iter()
        .map(|l| Splash::intro(l, INTRO - 1).cells())
        .collect();
    for cells in &firsts {
        assert_eq!(shape(cells), shape(&base), "same cells, same colours");
        // edges, blocks and rails stay as rendered
        for (c, b) in cells.iter().zip(&base) {
            if "|/\\━█▀▄─".contains(b.ch) {
                assert_eq!(c.ch, b.ch);
            }
        }
    }
    assert!(
        firsts.iter().any(|c| glyphs(c) != glyphs(&base)),
        "the fill changes"
    );
    assert!(
        firsts.windows(2).any(|w| glyphs(&w[0]) != glyphs(&w[1])),
        "and differs between runs"
    );
    // within a run a cell keeps its stand-in from frame to frame
    let at = |l: &Logo, f| {
        Splash::intro(l, f)
            .cells()
            .into_iter()
            .map(|c| ((c.x, c.y), c.ch))
            .collect::<std::collections::HashMap<_, _>>()
    };
    let (plain_a, plain_b) = (at(&plain, INTRO - 2), at(&plain, INTRO - 1));
    let (run_a, run_b) = (at(&runs[0], INTRO - 2), at(&runs[0], INTRO - 1));
    for (xy, ch) in &plain_a {
        if plain_b.get(xy) == Some(ch) {
            assert_eq!(run_a[xy], run_b[xy]);
        }
    }
}
