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

//! Screens drawn from fixtures/inversion-bad.kev on a test backend.

use super::*;
use crate::tui::app::tests::bad;
use crate::tui::timeline::ORANGE;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::KeyCode;
use ratatui::Terminal;
use std::path::Path;

pub fn render(app: &App, lanes: Option<&[Lane]>, width: u16, height: u16) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| draw(f, app, lanes)).unwrap();
    terminal.backend().buffer().clone()
}

fn screen(app: &App) -> String {
    text(&render(app, None, 120, 32))
}

pub fn text(buffer: &Buffer) -> String {
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                + "\n"
        })
        .collect()
}

#[test]
fn inversions_screen_names_the_threads() {
    // the seventh inversion is the first 25.01 ms one
    let app = (0..6)
        .fold(bad(), |a, _| a.key(KeyCode::Down))
        .key(KeyCode::Char('d'));
    let out = screen(&app);
    assert!(out.contains("worst 25.01 ms"), "{out}");
    // the report's columns, in the report's order
    let head = out.lines().find(|l| l.contains("medium (ran)")).unwrap();
    let at = |h| head.find(h).unwrap();
    assert!(
        at("mutex") < at("owner") && at("waiter") < at("start"),
        "{head}"
    );
    assert!(out.contains("tid 4 prio 30"));
    assert!(out.contains("tid 2 prio 10"));
    assert!(out.contains("tid 3 prio 20"));
    assert!(
        out.contains("waiter tid 4 prio 30 (pid 569362) blocked 25.01 ms"),
        "{out}"
    );
    assert!(out.contains("data/ichnos-demo"));
}

#[test]
fn chained_owner_shows_the_chain_end() {
    let mut app = bad().key(KeyCode::Char('d'));
    app.summary.inversions[0].chain_end = Some(ichnos_core::ThreadPrio {
        pid: 1,
        tid: 6,
        priority: 10,
    });
    let out = screen(&app);
    assert!(
        out.contains("tid 2 prio 10, itself waiting on tid 6 prio 10"),
        "{out}"
    );
    assert!(
        out.contains("held by owner tid 2 prio 10 (pid 569362), itself waiting on tid 6 prio 10"),
        "{out}"
    );
}

#[test]
fn gate_screen_fails_bad_against_fixed() {
    let mut app = bad().key(KeyCode::Char('4'));
    assert!(screen(&app).contains("no gate: run with --compare"));
    let options = ichnos_core::GateOptions {
        max_regress: 0.2,
        fail_on_inversion: true,
    };
    app.gate = Some(crate::tui::tests::gated(&app.summary, &options));
    let out = screen(&app);
    assert!(out.contains("Gate: FAIL, 9 of 10 checks failed"), "{out}");
    assert!(out.contains("FAIL   inversions"), "{out}");
    // the first row's full message wraps in the bottom pane
    assert!(out.contains("2 prio 10 while tid 3 prio 20 ran"), "{out}");
}

#[test]
fn latency_and_hostile_names() {
    let mut app = bad().key(KeyCode::Char('2'));
    let out = screen(&app);
    assert!(out.contains("300 loops, 16 deadline misses"), "{out}");
    assert!(out.contains("wake latency") && out.contains("16.71 ms"));
    app.summary.threads[0].name = Some("x\u{1b}[2Jy".into());
    let out = screen(&app.key(KeyCode::Char('3')));
    assert!(out.contains(r"x\u{1b}[2Jy"), "{out}");
}

/// The timeline of the first bad-fixture inversion, lanes read from the trace.
fn timeline(width: u16, height: u16) -> (App, Buffer) {
    let app = bad().key(KeyCode::Char('t'));
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/inversion-bad.kev"
    ));
    let (_, index) = crate::tui::lane_index::summarize(path, &Default::default()).unwrap();
    let lanes = crate::tui::read_lanes(path, &index, &app).unwrap();
    let buffer = render(&app, Some(&lanes), width, height);
    (app, buffer)
}

#[test]
fn timeline_draws_the_three_lanes_and_the_inversion() {
    let (app, buffer) = timeline(120, 30);
    let out = text(&buffer);
    for label in ["high   tid 4 p30", "low    tid 2 p10", "medium tid 3 p20"] {
        assert!(out.contains(label), "{label}\n{out}");
    }
    let duration = crate::units::ns(app.summary.inversions[0].duration_ns);
    assert!(
        out.contains(&format!("inversion 1 of 16, {duration}")),
        "{out}"
    );
    assert!(out.contains(&format!(" {duration} ━")), "{out}");
    assert!(out.contains("Left/Right inversion"), "{out}");
    let waiter = out
        .lines()
        .position(|l| l.contains("high   tid 4"))
        .unwrap() as u16;
    let orange = (0..buffer.area.width).filter(|&x| buffer[(x, waiter)].fg == ORANGE);
    assert!(orange.count() > 40, "{out}");
    // the loading line shows until the lanes are read
    let loading = text(&render(&app, None, 120, 30));
    assert!(
        loading.contains("loading: reading the trace up to"),
        "{loading}"
    );
}

#[test]
fn timeline_snapshot_and_small_terminal() {
    let (_, buffer) = timeline(160, 45);
    let out = text(&buffer);
    assert!(out.contains("priority change"), "{out}");
    // `cargo test -p ichnos-cli snapshot -- --nocapture` prints the screen
    eprintln!("{out}");
    let small = text(&timeline(100, 30).1);
    eprintln!("{small}");
    assert!(small.contains("medium tid 3 p20"), "{small}");
    let least = text(&timeline(60, 15).1);
    assert!(
        least.contains("medium tid 3 p20") && least.contains("ms"),
        "{least}"
    );
}

/// Each lane's label row, bar rows and first bar row, in screen order.
fn lanes_on(buffer: &Buffer) -> Vec<(u16, u16, u16)> {
    let width = buffer.area.width;
    let cells = |y: u16, from: u16, to: u16| -> String {
        (from..to).map(|x| buffer[(x, y)].symbol()).collect()
    };
    // the bar starts after the 20 label columns and the border
    let bar = |y: u16| cells(y, 21, width - 1);
    let bare = |y: u16| cells(y, 1, 21).trim().is_empty();
    let labels = ["high   tid 4 p30", "low    tid 2 p10", "medium tid 3 p20"];
    let rows = (0..buffer.area.height).map(|y| (y, cells(y, 1, 21)));
    let found: Vec<u16> = rows
        .filter(|(_, l)| labels.iter().any(|label| l.starts_with(label)))
        .map(|(y, _)| y)
        .collect();
    assert_eq!(found.len(), labels.len(), "{}", text(buffer));
    found
        .into_iter()
        .map(|y| {
            let same = |r: u16| bare(r) && bar(r) == bar(y);
            let up = (1..=y).take_while(|k| same(y - k)).count() as u16;
            let down = (1..).take_while(|k| same(y + k)).count() as u16;
            (y, up + down + 1, y - up)
        })
        .collect()
}

#[test]
fn timeline_lanes_fill_the_height_with_labels_on_the_middle_row() {
    for (w, h, min_bar) in [(100, 30, 3), (200, 60, 8)] {
        let (_, buffer) = timeline(w, h);
        let out = text(&buffer);
        let lanes = lanes_on(&buffer);
        for &(label, rows, top) in &lanes {
            assert!(rows >= min_bar, "{w}x{h} bar of {rows}\n{out}");
            assert_eq!(label - top, rows / 2, "{w}x{h} label off centre\n{out}");
        }
        // from the first bar to the last row of notes, over half the view
        let (_, rows, _) = lanes[2];
        let span = lanes[2].2 + rows + 1 - lanes[0].2;
        let inner = h - 3 - 1 - 2;
        assert!(
            span * 2 > inner,
            "{w}x{h} lanes span {span} of {inner}\n{out}"
        );
    }
}

#[test]
fn threads_screen_from_an_in_memory_summary() {
    use crate::test_summary::{stats, SummaryBuilder};
    let s = SummaryBuilder::new()
        .all_processes()
        .thread(7, 20, "pf purge", Some(stats(5, 138_200)))
        .build();
    let app = App::new("t.kev".into(), s, None).key(KeyCode::Char('3'));
    let out = screen(&app);
    assert!(out.contains("ichnos: t.kev (all processes)"), "{out}");
    assert!(out.contains("pf purge"), "{out}");
    assert!(out.contains("138.2 us"), "{out}");
}

#[test]
fn help_popup_lists_the_keys_over_the_table() {
    let out = screen(&bad().key(KeyCode::Char('?')));
    assert!(out.contains("Keys (? or Esc closes)"), "{out}");
    assert!(out.contains("PageUp, PageDown"), "{out}");
    assert!(out.contains("Ctrl-C"), "{out}");
    // the table still shows around the popup, and the footer names ?
    assert!(out.contains("Priority inversions"), "{out}");
    assert!(screen(&bad()).contains("? help"));
}

#[test]
fn small_terminal_shows_the_minimum_size() {
    for (w, h) in [(59, 30), (100, 14), (20, 5)] {
        let out = text(&render(&bad(), None, w, h));
        assert!(out.contains("terminal too small"), "{w}x{h}\n{out}");
    }
    let out = text(&render(&bad(), None, 60, 15));
    assert!(out.contains("Priority inversions"), "{out}");
}

#[test]
fn long_table_gets_a_scrollbar_and_keeps_the_selection_visible() {
    // 16 inversions do not fit in 20 rows: the table scrolls to the last
    let app = bad().key(KeyCode::End);
    let buffer = render(&app, None, 120, 20);
    let out = text(&buffer);
    let edge = |b: &Buffer, y: u16| b[(119, y)].symbol().to_string();
    assert!((4..18).any(|y| edge(&buffer, y) == "█"), "{out}");
    let last = crate::units::ns(app.summary.inversions[15].duration_ns);
    let selected = (4..18).find(|&y| buffer[(1, y)].modifier.contains(Modifier::REVERSED));
    assert!(selected.is_some(), "{out}");
    assert!(out
        .lines()
        .nth(usize::from(selected.unwrap()))
        .unwrap()
        .contains(&last));
    // a table that fits has a plain border down to the trace map
    let fits = render(&bad(), None, 120, 32);
    assert!((4..21).all(|y| edge(&fits, y) == "│"), "{}", text(&fits));
}

#[test]
fn detail_pane_fits_its_text_and_wraps_at_narrow_widths() {
    let app = bad().key(KeyCode::Char('d'));
    let top = |out: &str| out.lines().position(|l| l.contains("Detail (Esc")).unwrap();
    // five lines and two borders above the footer at 120x32
    let wide = screen(&app);
    assert_eq!(top(&wide), 32 - 1 - 7, "{wide}");
    // wrapped at 60 columns it takes more rows, and loses no words
    let narrow = text(&render(&app, None, 60, 32));
    assert!(top(&narrow) < top(&wide), "{narrow}");
    assert!(
        narrow.contains("cpu 0") && narrow.contains("trace start"),
        "{narrow}"
    );
    // capped at half the body on a short screen
    let short = text(&render(&app, None, 60, 15));
    assert!(top(&short) >= 3 + 11 / 2, "{short}");
}
