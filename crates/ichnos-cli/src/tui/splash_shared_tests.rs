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

//! The terminal draws the same glyphs as the shared frame the playground
//! shows.

use super::*;
use ichnos_report::splash::frame;
use ichnos_report::splash::logo::TITLE_AT;
use ratatui::backend::TestBackend;
use ratatui::Terminal;

/// The terminal's glyph rows for `frame_no` with the paw fill of `seed`.
fn terminal_rows(cols: u16, rows: u16, frame_no: u32, seed: u64) -> Vec<String> {
    let art = shared::pick(cols, rows).unwrap();
    let logo = art.logo.seeded(seed);
    let title = art.title;
    let mut terminal = Terminal::new(TestBackend::new(cols, rows)).unwrap();
    let splash = Splash::intro(&logo, frame_no);
    terminal
        .draw(|f| draw(f, &splash, title.as_ref(), "", false))
        .unwrap();
    let buffer = terminal.backend().buffer();
    let row = |y| (0..cols).map(|x| buffer[(x, y)].symbol()).collect();
    (0..rows).map(row).collect()
}

#[test]
fn the_terminal_and_the_shared_frame_show_the_same_glyphs() {
    for (cols, rows) in [(70, 28), (97, 35), (108, 32)] {
        for frame_no in [0, 6, TITLE_AT + 2, INTRO - 1] {
            let ms = u64::from(frame_no) * FRAME_MS;
            let shared = frame(ms, cols, rows, 42).unwrap().text();
            assert_eq!(terminal_rows(cols, rows, frame_no, 42), shared);
        }
    }
}
