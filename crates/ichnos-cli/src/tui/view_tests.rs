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
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::KeyCode;
use ratatui::Terminal;

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(120, 32)).unwrap();
    terminal.draw(|f| draw(f, app)).unwrap();
    let buffer = terminal.backend().buffer();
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
        .key(KeyCode::Enter);
    let out = screen(&app);
    assert!(out.contains("worst 25.01 ms"), "{out}");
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
fn gate_screen_fails_bad_against_fixed() {
    let mut app = bad().key(KeyCode::Char('4'));
    assert!(screen(&app).contains("no gate: run with --compare"));
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/inversion-fixed.kev"
    );
    let fixed = crate::load::summarize(path.as_ref(), &Default::default()).unwrap();
    let base = ichnos_core::Baseline::new("test".into(), vec![], &[fixed]);
    let runs = std::slice::from_ref(&app.summary);
    let checks = ichnos_core::gate(&base, runs, &crate::tui::OPTIONS);
    app.gate = Some(crate::gate::lines(&checks));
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
