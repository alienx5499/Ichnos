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

use crate::report::{inversion_row, totals_title, INVERSION_HEADER};
use crate::tui::app::App;
use crate::tui::layout::split_bottom;
use crate::tui::timeline;
use crate::tui::view::grid;
use ratatui::layout::Rect;
use ratatui::widgets::{Block, Paragraph, Wrap};
use ratatui::Frame;

/// The selected inversion in words, when the detail pane is open.
pub fn pane(app: &App) -> Option<Paragraph<'static>> {
    let s = &app.summary;
    let i = s.inversions.get(app.row).filter(|_| app.detail)?;
    Some(
        Paragraph::new(timeline::detail(i, &s.trace).join("\n"))
            .wrap(Wrap { trim: true })
            .block(Block::bordered().title(" Detail (Esc closes) ")),
    )
}

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let s = &app.summary;
    let title = totals_title("Priority inversions", &s.inversion_totals);
    let rows = s.inversions.iter().map(|i| inversion_row(s, i));
    let pane = pane(app);
    let (table_area, detail_area) = split_bottom(area, pane.as_ref());
    grid(
        frame,
        table_area,
        &title,
        &INVERSION_HEADER,
        rows.collect(),
        app.row,
    );
    if let (Some(pane), Some(area)) = (pane, detail_area) {
        frame.render_widget(pane, area);
    }
}
