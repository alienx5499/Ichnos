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

//! The Inversions tab: one row per inversion, the selected one in words below.

use crate::report::{inversion_row, totals_title, INVERSIONS, INVERSION_HEADER};
use crate::tui::app::{App, Pane};
use crate::tui::layout::inversion_areas;
use crate::tui::view::grid_window;
use crate::tui::{timeline, trace_map};
use ratatui::layout::Rect;
use ratatui::widgets::{Block, Paragraph, Wrap};
use ratatui::Frame;

/// The selected inversion in words, when the detail pane is open.
pub fn pane(app: &App) -> Option<Paragraph<'static>> {
    let s = &app.summary;
    let (_, i) = app.inversion().filter(|_| app.pane == Pane::Detail)?;
    Some(
        Paragraph::new(timeline::detail(i, &s.trace).join("\n"))
            .wrap(Wrap { trim: true })
            .block(Block::bordered().title(" Detail (Esc closes) ")),
    )
}

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let s = &app.summary;
    let title =
        totals_title(INVERSIONS, &s.inversion_totals) + &app.filter_note(s.inversions.len());
    let (table_area, map_area, detail_area) = inversion_areas(area, app);
    grid_window(
        frame,
        table_area,
        &title,
        &INVERSION_HEADER,
        app.rows(),
        app.row,
        |range| {
            range
                .filter_map(|pos| app.visible_at(pos))
                .map(|k| inversion_row(s, &s.inversions[k]))
                .collect()
        },
    );
    if let Some(map_area) = map_area {
        trace_map::draw(frame, map_area, app);
    }
    if let (Some(pane), Some(area)) = (pane(app), detail_area) {
        frame.render_widget(pane, area);
    }
}
