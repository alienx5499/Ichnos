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

use crate::describe::thread;
use crate::tui::app::App;
use crate::tui::timeline;
use crate::tui::view::grid;
use crate::units::ns;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Line;
use ratatui::widgets::{Block, Paragraph};
use ratatui::Frame;

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let s = &app.summary;
    let t = &s.inversion_totals;
    let title = format!(
        "Priority inversions: {}, worst {}, total {}",
        t.count,
        ns(t.worst_ns),
        ns(t.total_ns)
    );
    let rows = s.inversions.iter().map(|i| {
        vec![
            ns(s.trace.since_start(i.start_ns)),
            ns(i.duration_ns),
            format!("{:#x}", i.sync_p),
            thread(&i.waiter),
            thread(&i.owner),
            thread(&i.medium),
        ]
    });
    let header = [
        "start",
        "duration",
        "mutex",
        "waiter",
        "owner",
        "medium (ran)",
    ];
    let selected = s.inversions.get(app.row).filter(|_| app.detail);
    let (table_area, detail_area) = match selected {
        Some(_) => {
            let [a, b] = Layout::vertical([Constraint::Min(0), Constraint::Length(7)]).areas(area);
            (a, Some(b))
        }
        None => (area, None),
    };
    grid(frame, table_area, &title, &header, rows.collect(), app.row);
    if let (Some(i), Some(area)) = (selected, detail_area) {
        let text: Vec<Line> = timeline::detail(i, &s.trace)
            .into_iter()
            .map(Line::from)
            .collect();
        frame.render_widget(
            Paragraph::new(text).block(Block::bordered().title(" Detail (Esc closes) ")),
            area,
        );
    }
}
