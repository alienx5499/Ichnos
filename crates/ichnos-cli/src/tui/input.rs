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

//! Terminal events as viewer state changes: keys, the wheel and clicks.

use super::app::{App, Pane};
use super::{layout, trace_map};
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};

/// The state after `event` on a terminal of `size`.
pub fn apply(app: App, event: &Event, size: Rect) -> App {
    let app = App {
        page: layout::page(size, &app),
        ..app
    };
    match event {
        // raw mode turns Ctrl-C into a key press, so it quits here
        Event::Key(key)
            if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            App { quit: true, ..app }
        }
        Event::Key(key) if key.kind == KeyEventKind::Press => app.key(key.code),
        Event::Mouse(mouse) => self::mouse(app, mouse, size),
        _ => app,
    }
}

/// The wheel scrolls the table, or zooms the Timeline (up is in); a left
/// click on a tab title opens that tab, one on the trace map selects the
/// inversion nearest to it.
fn mouse(app: App, mouse: &MouseEvent, size: Rect) -> App {
    let timeline = app.pane == Pane::Timeline;
    match mouse.kind {
        MouseEventKind::ScrollDown if timeline => app.key(KeyCode::Char('-')),
        MouseEventKind::ScrollUp if timeline => app.key(KeyCode::Char('+')),
        MouseEventKind::ScrollDown => app.key(KeyCode::Down),
        MouseEventKind::ScrollUp => app.key(KeyCode::Up),
        MouseEventKind::Down(MouseButton::Left) => click(app, mouse, size),
        _ => app,
    }
}

fn click(app: App, mouse: &MouseEvent, size: Rect) -> App {
    let (x, y) = (mouse.column, mouse.row);
    if let Some(tab) = layout::tab_at(size, x, y) {
        return app.switch(tab);
    }
    let on_map = layout::map(size, &app).filter(|m| m.contains(Position::new(x, y)));
    match on_map.and_then(|m| trace_map::click(&app, m, x)) {
        Some(row) => App { row, ..app },
        None => app,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::app::{tests::bad, Tab};
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyEvent, KeyEventState};
    use ratatui::Terminal;

    const SIZE: Rect = Rect::new(0, 0, 120, 32);

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> Event {
        Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    }

    /// Where `label` starts on the drawn tab bar.
    fn column_of(app: &App, label: &str) -> u16 {
        let mut terminal = Terminal::new(TestBackend::new(SIZE.width, SIZE.height)).unwrap();
        terminal
            .draw(|f| crate::tui::view::draw(f, app, None))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row: Vec<&str> = (0..SIZE.width).map(|x| buffer[(x, 1)].symbol()).collect();
        // borders and dividers are wider in bytes than in columns
        let row = row.concat();
        row[..row.find(label).unwrap()].chars().count() as u16
    }

    #[test]
    fn click_on_a_drawn_tab_title_opens_it() {
        for tab in Tab::ALL {
            let label = tab.label();
            let x = column_of(&bad(), &label);
            let down = MouseEventKind::Down(MouseButton::Left);
            // the padding each side of the title counts as the title
            for column in [x - 1, x, x + label.len() as u16] {
                let app = apply(bad().key(KeyCode::Char('d')), &mouse(down, column, 1), SIZE);
                assert_eq!(app.tab, tab, "{label} at {column}");
            }
        }
        let down = MouseEventKind::Down(MouseButton::Left);
        let x = column_of(&bad(), "3 Threads");
        // a divider, the border row and the body do nothing
        for (column, row) in [(x - 2, 1), (x, 0), (x, 10), (110, 1)] {
            let app = apply(
                bad().key(KeyCode::Char('2')),
                &mouse(down, column, row),
                SIZE,
            );
            assert_eq!(app.tab, Tab::Latency, "{column},{row}");
        }
    }

    #[test]
    fn wheel_scrolls_the_table_and_zooms_the_timeline() {
        let app = apply(bad(), &mouse(MouseEventKind::ScrollDown, 50, 10), SIZE);
        let app = apply(app, &mouse(MouseEventKind::ScrollDown, 50, 10), SIZE);
        assert_eq!(app.row, 2);
        let app = apply(app, &mouse(MouseEventKind::ScrollUp, 50, 10), SIZE);
        assert_eq!(app.row, 1);
        let app = app.key(KeyCode::Char('t'));
        let app = apply(app, &mouse(MouseEventKind::ScrollUp, 50, 10), SIZE);
        assert_eq!((app.zoom, app.row), (1, 1));
        let app = apply(app, &mouse(MouseEventKind::ScrollDown, 50, 10), SIZE);
        assert_eq!(app.zoom, 0);
    }

    #[test]
    fn keys_set_the_page_from_the_size_and_ctrl_c_quits() {
        let key = |code, modifiers, kind| {
            Event::Key(KeyEvent {
                code,
                modifiers,
                kind,
                state: KeyEventState::NONE,
            })
        };
        let press = key(KeyCode::PageDown, KeyModifiers::NONE, KeyEventKind::Press);
        // 32 rows: the table is as tall as its 16 rows, the trace map under it
        let app = apply(bad(), &press, SIZE);
        assert_eq!((app.page, app.row), (16, 15));
        let small = apply(bad(), &press, Rect::new(0, 0, 80, 20));
        assert_eq!((small.page, small.row), (7, 7));
        let release = key(KeyCode::Down, KeyModifiers::NONE, KeyEventKind::Release);
        assert_eq!(apply(bad(), &release, SIZE).row, 0);
        let ctrl_c = key(
            KeyCode::Char('c'),
            KeyModifiers::CONTROL,
            KeyEventKind::Press,
        );
        assert!(apply(bad(), &ctrl_c, SIZE).quit);
        assert!(!apply(bad(), &Event::FocusGained, SIZE).quit);
    }
}
