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

use crate::escape::clean;
use crate::gate;
use crate::tui::app::App;
use crate::tui::layout::split_bottom;
use crate::tui::view::grid;
use ratatui::layout::Rect;
use ratatui::widgets::{Block, Paragraph, Wrap};
use ratatui::Frame;

/// The selected check's full message; the table cuts it at the screen edge.
pub fn pane(app: &App) -> Option<Paragraph<'static>> {
    let line = app.gate.as_ref()?.get(app.row)?;
    Some(
        Paragraph::new(clean(&line.message))
            .wrap(Wrap { trim: true })
            .block(Block::bordered().title(format!(" {} ", line.name))),
    )
}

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
    let pane = pane(app);
    let (top, bottom) = split_bottom(area, pane.as_ref());
    grid(
        frame,
        top,
        &title,
        &gate::HEADER,
        gate::rows(lines),
        app.row,
    );
    if let (Some(pane), Some(area)) = (pane, bottom) {
        frame.render_widget(pane, area);
    }
}
