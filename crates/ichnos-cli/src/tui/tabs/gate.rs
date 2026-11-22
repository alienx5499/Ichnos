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

//! The Gate tab: one row per check, the selected message wrapped below.

use crate::doc::clean;
use crate::gate;
use crate::tui::app::App;
use crate::tui::view::grid;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::widgets::{Block, Paragraph, Wrap};
use ratatui::Frame;

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let Some(lines) = &app.gate else {
        let text = "no gate: run with --compare <trace> or --baseline <json>";
        frame.render_widget(
            Paragraph::new(text).block(Block::bordered().title("Gate")),
            area,
        );
        return;
    };
    let title = format!("Gate: {}", gate::verdict_words(gate::verdict(lines)));
    // the detail column is cut at the screen edge; the selected one wraps below
    let [top, bottom] = Layout::vertical([Constraint::Min(0), Constraint::Length(5)]).areas(area);
    grid(
        frame,
        top,
        &title,
        &gate::HEADER,
        gate::rows(lines),
        app.row,
    );
    if let Some(line) = lines.get(app.row) {
        frame.render_widget(
            Paragraph::new(clean(&line.message))
                .wrap(Wrap { trim: true })
                .block(Block::bordered().title(format!(" {} ", line.name))),
            bottom,
        );
    }
}
