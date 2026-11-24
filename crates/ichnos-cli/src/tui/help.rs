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

//! The `?` popup: every key and mouse action, centred over the screen.

use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::widgets::{Block, Clear, Padding, Paragraph};
use ratatui::Frame;

/// Each key and what it does, in the order docs/tui.md lists them.
const KEYS: [(&str, &str); 16] = [
    ("Tab, Shift-Tab, 1-4", "switch tab"),
    ("j, k, Up, Down", "move the selection"),
    ("PageUp, PageDown", "move a screen of rows"),
    ("Home, End", "first or last row"),
    ("Enter, t", "open the Timeline of the inversion"),
    ("d", "open or close the inversion detail"),
    ("Left, Right", "previous or next inversion"),
    ("+, -", "zoom the Timeline in or out"),
    ("/", "filter the rows; Enter keeps, Esc clears"),
    ("wheel", "scroll the table, zoom the Timeline"),
    ("click a tab title", "switch to that tab"),
    ("click the trace map", "select the nearest inversion"),
    ("?", "open or close this help"),
    ("Esc", "close help, Timeline, detail or filter"),
    ("Esc, q", "quit"),
    ("Ctrl-C", "quit"),
];

const TITLE: &str = " Keys (? or Esc closes) ";

pub fn draw(frame: &mut Frame, area: Rect) {
    let wide = KEYS.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
    let lines: Vec<String> = KEYS
        .iter()
        .map(|(key, action)| format!("{key:<wide$}  {action}"))
        .collect();
    let text = lines.iter().map(String::len).max().unwrap_or(0);
    // borders and a space each side; the box shrinks with the screen
    let width = (text.max(TITLE.len()) + 4).min(usize::from(area.width)) as u16;
    let height = (lines.len() + 2).min(usize::from(area.height)) as u16;
    let [popup] = Layout::horizontal([Constraint::Length(width)])
        .flex(Flex::Center)
        .areas(area);
    let [popup] = Layout::vertical([Constraint::Length(height)])
        .flex(Flex::Center)
        .areas(popup);
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(lines.join("\n")).block(
            Block::bordered()
                .title(TITLE)
                .padding(Padding::horizontal(1)),
        ),
        popup,
    );
}
