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

//! The trace map: bucketing and lookup, then drawn from
//! fixtures/inversion-bad.kev on a test backend.

use super::*;
use crate::tui::app::tests::bad;
use crate::tui::search::tests::{mixed, typed};
use crate::tui::view::tests::{render, text};
use crate::tui::{input, layout};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::MouseEventKind;
use ratatui::crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEvent};

const SCALE: Scale = Scale {
    from: 0,
    to: 100,
    width: 10,
};

#[test]
fn bucket_keeps_the_longest_per_column() {
    let spans = [(5, 3), (7, 9), (55, 1), (100, 2)];
    let columns = bucket(&spans, SCALE);
    assert_eq!(
        columns,
        [
            Some(1),
            None,
            None,
            None,
            None,
            Some(2),
            None,
            None,
            None,
            Some(3)
        ]
    );
    assert_eq!(bucket(&[], SCALE), [None; 10]);
}

#[test]
fn nearest_finds_the_closest_filled_column() {
    let columns = bucket(&[(5, 3), (55, 1), (100, 2)], SCALE);
    assert_eq!(nearest(&columns, 0), Some(0));
    assert_eq!(nearest(&columns, 2), Some(0));
    // 3 is two from column 5 and three from column 0
    assert_eq!(nearest(&columns, 3), Some(1));
    assert_eq!(nearest(&columns, 7), Some(1), "a tie goes left");
    assert_eq!(nearest(&columns, 40), Some(2));
    assert_eq!(nearest(&[None, None], 1), None);
}

#[test]
fn level_scales_to_the_worst() {
    assert_eq!(level(10, 10), 24);
    assert_eq!(level(5, 10), 12);
    assert_eq!(level(0, 10), 1, "a short one still shows");
    assert_eq!(level(7, 0), 24);
}

/// The map's area on the drawn screen.
fn map_of(app: &App, width: u16, height: u16) -> Rect {
    layout::map(Rect::new(0, 0, width, height), app).expect("the map fits")
}

/// Columns (screen x) of the map's bar rows holding a bar, and the orange ones.
fn bars(buffer: &Buffer, map: Rect) -> (Vec<u16>, Vec<u16>) {
    let inner = Block::bordered().inner(map);
    let rows = inner.y..inner.y + BARS;
    let filled = |x: u16| rows.clone().any(|y| buffer[(x, y)].symbol() != " ");
    let orange = |x: u16| rows.clone().any(|y| buffer[(x, y)].fg == ORANGE);
    let xs = inner.left()..inner.right();
    (
        xs.clone().filter(|&x| filled(x)).collect(),
        xs.filter(|&x| orange(x)).collect(),
    )
}

#[test]
fn map_draws_every_inversion_and_highlights_the_selected_one() {
    let app = bad().key(KeyCode::Down).key(KeyCode::Down);
    let buffer = render(&app, None, 120, 32);
    let out = text(&buffer);
    assert!(out.contains("Trace map"), "{out}");
    assert!(out.contains("0 ns") && out.contains("6.001 s"), "{out}");
    let map = map_of(&app, 120, 32);
    let (filled, orange) = bars(&buffer, map);
    // 16 inversions; a few start in the same column at this width
    assert!((12..=16).contains(&filled.len()), "{filled:?}\n{out}");
    let (spans, scale) = with_columns(&app, map.width - 2, |s, _, scale| (s.to_vec(), scale));
    let x = map.x + 1 + scale.col(spans[2].0) as u16;
    assert_eq!(orange, [x], "{out}");
    // the worst inversions reach the top row
    let top = map.y + 1;
    assert!(
        filled.iter().any(|&x| buffer[(x, top)].symbol() == "█"),
        "{out}"
    );
}

fn click_at(app: App, x: u16, y: u16) -> App {
    let event = Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    });
    input::apply(app, &event, Rect::new(0, 0, 120, 32))
}

#[test]
fn click_selects_the_nearest_inversion() {
    let app = bad();
    let map = map_of(&app, 120, 32);
    let (spans, scale) = with_columns(&app, map.width - 2, |s, _, scale| (s.to_vec(), scale));
    let x = |k: usize| map.x + 1 + scale.col(spans[k].0) as u16;
    // on the last inversion's bar, and just right of it in empty columns
    assert_eq!(click_at(bad(), x(15), map.y + 2).row, 15);
    assert_eq!(click_at(bad(), x(15) + 3, map.y + 4).row, 15);
    assert_eq!(click_at(bad(), map.x + 1, map.y + 2).row, 0);
    // the border and the table do nothing
    assert_eq!(click_at(bad().key(KeyCode::End), map.x, map.y + 2).row, 15);
    assert_eq!(click_at(bad().key(KeyCode::End), x(0), 10).row, 15);
    // arrows still move from the clicked row
    assert_eq!(click_at(bad(), x(15), map.y + 2).key(KeyCode::Up).row, 14);
}

#[test]
fn map_hides_when_the_table_would_lose_its_rows() {
    // 15 rows leave the table 11; it keeps them all
    let small = text(&render(&bad(), None, 60, 15));
    assert!(
        !small.contains("Trace map") && small.contains("Priority"),
        "{small}"
    );
    assert!(layout::map(Rect::new(0, 0, 60, 15), &bad()).is_none());
    // the detail pane takes the room on a short screen
    let app = bad().key(KeyCode::Char('d'));
    assert!(!text(&render(&app, None, 100, 20)).contains("Trace map"));
    // and the map is gone in the Timeline and on other tabs
    assert!(layout::map(Rect::new(0, 0, 120, 32), &bad().key(KeyCode::Char('t'))).is_none());
    assert!(layout::map(Rect::new(0, 0, 120, 32), &bad().key(KeyCode::Char('3'))).is_none());
    assert!(text(&render(&bad(), None, 100, 20)).contains("Trace map"));
}

#[test]
fn filter_leaves_only_matching_inversions_on_the_map() {
    let app = typed(mixed(), "abc").key(KeyCode::Enter).key(KeyCode::Down);
    let buffer = render(&app, None, 120, 32);
    let out = text(&buffer);
    assert!(out.contains("filter \"abc\": 3 of 16"), "{out}");
    let map = map_of(&app, 120, 32);
    let (filled, orange) = bars(&buffer, map);
    assert_eq!(filled.len(), 3, "{out}");
    // the second match is inversion 5
    let scale = scale(&app, map.width - 2);
    let start = app.summary.inversions[5].start_ns;
    assert_eq!(orange, [map.x + 1 + scale.col(start) as u16], "{out}");
    // a click on the map selects among the matches
    let clicked = click_at(app, filled[2], map.y + 2);
    assert_eq!(clicked.inversion().unwrap().0, 9);
}

#[test]
fn filter_input_shows_in_the_footer_and_on_threads() {
    let out = text(&render(&typed(mixed(), "logg"), None, 120, 32));
    assert!(out.contains(" /logg█   Enter keep   Esc clear"), "{out}");
    assert!(out.contains("filter \"logg\": 1 of 16"), "{out}");
    let threads = typed(mixed().key(KeyCode::Char('3')), "logger");
    let out = text(&render(&threads, None, 120, 32));
    assert!(out.contains("Logger") && out.contains(": 1 of"), "{out}");
}

#[test]
fn table_fits_its_rows_and_fills_the_body_when_they_overflow() {
    // 16 rows, the header and borders from row 3; the map follows
    let tall = map_of(&bad(), 160, 45);
    assert_eq!(tall.y, 3 + 16 + 3);
    // a filter shrinks the table and pulls the map up
    let filtered = typed(mixed(), "abc").key(KeyCode::Enter);
    assert_eq!(map_of(&filtered, 160, 45).y, 3 + 3 + 3);
    // 20 rows overflow: the table scrolls and the map sits on the footer
    let short = map_of(&bad(), 120, 20);
    assert_eq!(short.bottom(), 20 - 1);
}

#[test]
fn frames_at_two_sizes() {
    // `cargo test -p ichnos-cli frames_at -- --nocapture` prints them
    let app = (0..6).fold(bad(), |a, _| a.key(KeyCode::Down));
    for (w, h) in [(100, 30), (160, 45)] {
        let out = text(&render(&app, None, w, h));
        eprintln!("{out}");
        // the map sits right under the table's bottom border
        let lines: Vec<&str> = out.lines().collect();
        let map = lines.iter().position(|l| l.contains("Trace map")).unwrap();
        assert!(lines[map - 1].starts_with('└'), "{w}x{h}\n{out}");
        assert!(lines[map - 2].contains("4.020 s"), "{w}x{h}\n{out}");
    }
    let filtered = typed(mixed(), "abc").key(KeyCode::Enter);
    eprintln!("{}", text(&render(&filtered, None, 100, 30)));
}

#[test]
fn cached_columns_follow_the_filter_and_the_width() {
    let app = mixed();
    let all = with_columns(&app, 80, |spans, _, _| spans.len());
    assert_eq!(all, 16);
    let app = typed(app, "abc");
    assert_eq!(with_columns(&app, 80, |spans, _, _| spans.len()), 3);
    assert_eq!(with_columns(&app, 40, |_, columns, _| columns.len()), 40);
    let app = app.key(KeyCode::Esc);
    assert_eq!(with_columns(&app, 40, |spans, _, _| spans.len()), all);
}
