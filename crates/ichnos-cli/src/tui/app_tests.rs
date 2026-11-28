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

//! Key handling on fixtures/inversion-bad.kev.

use super::*;
use std::path::Path;

/// The viewer on fixtures/inversion-bad.kev, without a gate.
pub fn bad() -> App {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/inversion-bad.kev"
    ));
    let summary = crate::load::summarize(path, &Default::default()).unwrap();
    App::new("inversion-bad.kev".into(), summary, None)
}

fn press(app: App, keys: &[KeyCode]) -> App {
    keys.iter().fold(app, |app, k| app.key(*k))
}

#[test]
fn tabs_cycle_both_ways_and_by_number() {
    let app = press(bad(), &[KeyCode::Tab, KeyCode::Tab]);
    assert_eq!(app.tab, Tab::Threads);
    let app = press(app, &[KeyCode::BackTab, KeyCode::BackTab, KeyCode::BackTab]);
    assert_eq!(app.tab, Tab::Gate);
    assert_eq!(press(app, &[KeyCode::Char('2')]).tab, Tab::Latency);
}

#[test]
fn rows_stay_in_the_table() {
    let app = press(bad(), &[KeyCode::Up, KeyCode::Char('k')]);
    assert_eq!(app.row, 0);
    let app = press(app, &[KeyCode::Down; 40]);
    assert_eq!(app.row, app.summary.inversions.len() - 1);
    // switching tabs starts at the top
    let app = press(app, &[KeyCode::Char('2'), KeyCode::Char('j')]);
    assert_eq!(app.row, 1);
    let app = press(app, &[KeyCode::Down; 5]);
    assert_eq!(app.row, 2);
    assert_eq!(press(app, &[KeyCode::Char('4'), KeyCode::Down]).row, 0);
}

#[test]
fn page_keys_jump_by_the_page_and_to_the_ends() {
    let last = bad().summary.inversions.len() - 1;
    let app = App { page: 5, ..bad() };
    let app = press(app, &[KeyCode::PageDown, KeyCode::PageDown]);
    assert_eq!(app.row, 10);
    assert_eq!(press(app, &[KeyCode::PageDown; 9]).row, last);
    let app = App { page: 5, ..bad() };
    let app = press(app, &[KeyCode::End]);
    assert_eq!(app.row, last);
    let app = press(app, &[KeyCode::PageUp]);
    assert_eq!(app.row, last - 5);
    assert_eq!(press(app, &[KeyCode::PageUp; 9]).row, 0);
    assert_eq!(press(bad(), &[KeyCode::End, KeyCode::Home]).row, 0);
    // a zero page still moves one row; an empty tab stays at 0
    assert_eq!(App { page: 0, ..bad() }.key(KeyCode::PageDown).row, 1);
    assert_eq!(press(bad(), &[KeyCode::Char('4'), KeyCode::End]).row, 0);
}

#[test]
fn question_mark_opens_help_and_it_takes_the_keys() {
    let app = press(bad(), &[KeyCode::Char('d'), KeyCode::Char('?')]);
    assert!(app.overlay == Overlay::Help && app.pane == Pane::Detail);
    // keys other than ?, Esc and q do nothing while help is open
    let app = press(app, &[KeyCode::Down, KeyCode::Char('2'), KeyCode::Enter]);
    assert!(
        app.overlay == Overlay::Help
            && app.tab == Tab::Inversions
            && app.row == 0
            && app.pane != Pane::Timeline
    );
    // Esc closes the help first, then the detail, then quits
    let app = press(app, &[KeyCode::Esc]);
    assert!(app.overlay != Overlay::Help && app.pane == Pane::Detail && !app.quit);
    assert!(press(bad(), &[KeyCode::Char('?'), KeyCode::Char('?')]).overlay != Overlay::Help);
    assert!(press(bad(), &[KeyCode::Char('?'), KeyCode::Char('q')]).quit);
    assert!(
        press(bad(), &[KeyCode::Char('?')])
            .switch(Tab::Gate)
            .overlay
            != Overlay::Help
    );
}

#[test]
fn d_opens_detail_and_esc_closes_it_before_quitting() {
    let app = press(bad(), &[KeyCode::Char('d')]);
    assert!(app.pane == Pane::Detail);
    let app = press(app, &[KeyCode::Esc]);
    assert!(app.pane != Pane::Detail && !app.quit);
    assert!(press(app, &[KeyCode::Esc]).quit);
    assert!(press(bad(), &[KeyCode::Char('3'), KeyCode::Char('d')]).pane != Pane::Detail);
    assert!(press(bad(), &[KeyCode::Char('q')]).quit);
}

#[test]
fn timeline_opens_steps_zooms_and_closes() {
    let app = press(bad(), &[KeyCode::Char('d'), KeyCode::Enter]);
    assert_eq!(app.pane, Pane::Timeline);
    let inv = app.summary.inversions[0].clone();
    let pad = (inv.duration_ns / 4).max(MIN_PAD_NS);
    let want = (inv.start_ns - pad, inv.start_ns + inv.duration_ns + pad);
    let (from, to) = app.window().unwrap();
    assert!(from.abs_diff(want.0) <= 1 && to.abs_diff(want.1) <= 1);
    let roles: Vec<_> = app
        .lane_threads()
        .iter()
        .map(|(r, t)| (r.label(), t.tid))
        .collect();
    assert_eq!(roles, [("high", 4), ("low", 2), ("medium", 3)]);
    // zoom in halves the window, and stays within its range
    let zoomed = press(app, &[KeyCode::Char('+')]);
    let (zf, zt) = zoomed.window().unwrap();
    assert!(((zt - zf) * 2).abs_diff(to - from) <= 2);
    let zoomed = press(zoomed, &[KeyCode::Char('-'); 9]);
    assert_eq!(zoomed.zoom, -3);
    let app = press(zoomed, &[KeyCode::Right, KeyCode::Right, KeyCode::Left]);
    assert_eq!(app.row, 1);
    assert_eq!(press(app, &[KeyCode::Left; 3]).row, 0);
    // Esc goes back to the table, a tab switch closes it, t opens it
    let app = press(bad(), &[KeyCode::Char('t')]);
    assert!(app.pane == Pane::Timeline);
    assert!(press(app, &[KeyCode::Char('2')]).pane != Pane::Timeline);
    let app = press(bad(), &[KeyCode::Char('t'), KeyCode::Esc]);
    assert!(app.pane != Pane::Timeline && !app.quit);
    assert!(press(bad(), &[KeyCode::Char('3'), KeyCode::Char('t')]).pane != Pane::Timeline);
    assert_eq!(press(bad(), &[KeyCode::Char('+')]).zoom, 0);
}

#[test]
fn timeline_window_saturates_on_huge_timestamps() {
    let mut app = press(bad(), &[KeyCode::Char('t')]);
    let inv = &mut app.summary.inversions[0];
    inv.start_ns = u64::MAX - 1;
    inv.duration_ns = u64::MAX / 2;
    let (from, to) = app.window().unwrap();
    assert!(from < u64::MAX - 1 && to == u64::MAX, "{from} {to}");
    app.zoom = -3;
    assert_eq!(app.window(), Some((0, u64::MAX)));
}

#[test]
fn the_view_is_one_pane_under_at_most_one_overlay() {
    let mode = |app: &App| (app.pane, app.overlay);
    let app = press(bad(), &[KeyCode::Char('d')]);
    assert_eq!(mode(&app), (Pane::Detail, Overlay::None));
    let app = press(app, &[KeyCode::Char('?')]);
    assert_eq!(mode(&app), (Pane::Detail, Overlay::Help));
    let app = press(app, &[KeyCode::Esc, KeyCode::Char('/')]);
    assert_eq!(mode(&app), (Pane::Detail, Overlay::Filter));
    // the filter takes '?' as text, so help cannot open over it
    let keys = [KeyCode::Char('?'), KeyCode::Backspace, KeyCode::Enter];
    let app = press(app, &keys);
    assert_eq!(mode(&app), (Pane::Detail, Overlay::None));
    // the Timeline replaces the detail; Esc goes back to the table
    let app = press(app, &[KeyCode::Esc, KeyCode::Char('d'), KeyCode::Char('t')]);
    assert_eq!(mode(&app), (Pane::Timeline, Overlay::None));
    let app = press(app, &[KeyCode::Char('/'), KeyCode::Char('?')]);
    assert_eq!(mode(&app), (Pane::Timeline, Overlay::Help));
    let app = press(app, &[KeyCode::Esc, KeyCode::Esc]);
    assert_eq!(mode(&app), (Pane::Table, Overlay::None));
    // a tab switch resets both
    let app = press(app, &[KeyCode::Char('d'), KeyCode::Char('?')]).switch(Tab::Threads);
    assert_eq!(mode(&app), (Pane::Table, Overlay::None));
}
