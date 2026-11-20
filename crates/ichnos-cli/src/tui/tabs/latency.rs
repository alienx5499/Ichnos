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

//! The Latency tab: the marker statistics, and the selected one as bars.

use crate::report::{markers_title, stat_row, NO_MARKERS, STAT_HEADER};
use crate::tui::app::App;
use crate::tui::view::grid;
use crate::units::ns;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::widgets::{Bar, BarChart, BarGroup, Block, Paragraph};
use ratatui::Frame;

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let title = markers_title(&app.summary.markers);
    let stats = app.latency();
    if stats.is_empty() {
        frame.render_widget(
            Paragraph::new(NO_MARKERS).block(Block::bordered().title(title)),
            area,
        );
        return;
    }
    let [top, chart] = Layout::vertical([
        Constraint::Length(stats.len() as u16 + 3),
        Constraint::Min(0),
    ])
    .areas(area);
    let rows = stats.iter().map(|(name, st)| stat_row(name, st));
    grid(frame, top, &title, &STAT_HEADER, rows.collect(), app.row);
    // shortcut: percentiles of the selected metric; per-loop values are not in the Summary.
    if let Some((name, st)) = stats.get(app.row) {
        let bars: Vec<Bar> = [
            ("p50", st.p50_ns),
            ("p90", st.p90_ns),
            ("p99", st.p99_ns),
            ("max", st.max_ns),
        ]
        .into_iter()
        .map(|(label, v)| {
            Bar::default()
                .value(v)
                .label(label.into())
                .text_value(ns(v))
        })
        .collect();
        frame.render_widget(
            BarChart::default()
                .block(Block::bordered().title(format!(" {name} ")))
                .data(BarGroup::default().bars(&bars))
                .bar_width(10)
                .bar_gap(2),
            chart,
        );
    }
}
