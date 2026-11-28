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

//! Draws an `App` into a frame. Every string goes through `doc::clean`, so
//! trace text (thread and process names) cannot move the cursor or recolour.

use super::app::{App, Overlay, Pane, Tab};
use super::{help, layout, tabs, timeline};
use crate::doc::clean;
use ichnos_core::Lane;
use ratatui::layout::{Constraint, Margin, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{
    Block, Paragraph, Row, Scrollbar, ScrollbarOrientation, ScrollbarState, Table, TableState,
    Tabs, Wrap,
};
use ratatui::Frame;

const KEYS: &str =
    " ? help   Tab/1-4 switch   j/k move   Enter/t timeline   d detail   / filter   q quit";
const TIMELINE_KEYS: &str = " ? help   Left/Right inversion   +/- zoom   Esc back   q quit";
const FILTER_KEYS: &str = "Enter keep   Esc clear";

/// `lanes` are the selected inversion's, once read; the timeline shows
/// a loading line until then.
pub fn draw(frame: &mut Frame, app: &App, lanes: Option<&[Lane]>) {
    if layout::too_small(frame.area()) {
        let text = Paragraph::new(layout::TOO_SMALL).wrap(Wrap { trim: true });
        frame.render_widget(text, frame.area());
        return;
    }
    let [head, body, foot] = layout::screen(frame.area());
    let process = app
        .summary
        .process
        .as_ref()
        .map_or("all processes".into(), |p| {
            format!("pid {} {}", p.pid, p.name.as_deref().unwrap_or("unnamed"))
        });
    frame.render_widget(
        Tabs::new(Tab::ALL.map(Tab::label))
            .select(Tab::ALL.iter().position(|t| *t == app.tab))
            .highlight_style(Style::new().add_modifier(Modifier::REVERSED))
            .block(Block::bordered().title(clean(&format!(" ichnos: {} ({process}) ", app.title)))),
        head,
    );
    match app.tab {
        Tab::Inversions if app.pane == Pane::Timeline => timeline::draw(frame, body, app, lanes),
        Tab::Inversions => tabs::inversions::draw(frame, body, app),
        Tab::Latency => tabs::latency::draw(frame, body, app),
        Tab::Threads => tabs::threads::draw(frame, body, app),
        Tab::Gate => tabs::gate::draw(frame, body, app),
    }
    // the filter input takes the key hints' row while it is open
    let hints = if app.overlay == Overlay::Filter {
        Paragraph::new(clean(&format!(" /{}█   {FILTER_KEYS}", app.filter)))
    } else {
        let keys = if app.pane == Pane::Timeline {
            TIMELINE_KEYS
        } else {
            KEYS
        };
        Paragraph::new(keys).style(Style::new().fg(Color::DarkGray))
    };
    frame.render_widget(hints, foot);
    if app.overlay == Overlay::Help {
        help::draw(frame, body);
    }
}

/// A bordered table with columns as wide as their widest cell and the
/// selected row highlighted; rows reading `FAIL` in the first cell are red.
/// A scrollbar on the right border shows when the rows overflow.
pub(super) fn grid(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    header: &[&str],
    rows: Vec<Vec<String>>,
    row: usize,
) {
    let rows: Vec<Vec<String>> = rows
        .iter()
        .map(|r| r.iter().map(|c| clean(c)).collect())
        .collect();
    let widths: Vec<Constraint> = (0..header.len())
        .map(|c| {
            let widest = rows.iter().map(|r| r[c].chars().count()).max().unwrap_or(0);
            Constraint::Length(widest.max(header[c].len()) as u16)
        })
        .collect();
    let total = rows.len();
    let body = rows.into_iter().map(|r| {
        let style = match r.first().map(String::as_str) {
            Some("FAIL") => Style::new().fg(Color::Red),
            _ => Style::new(),
        };
        Row::new(r).style(style)
    });
    let table = Table::new(body, widths)
        .header(Row::new(header.to_vec()).style(Style::new().add_modifier(Modifier::BOLD)))
        .block(Block::bordered().title(format!(" {} ", clean(title))))
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    let mut state = TableState::default().with_selected(Some(row));
    frame.render_stateful_widget(table, area, &mut state);
    if total > layout::visible_rows(area) {
        let mut bar = ScrollbarState::new(total).position(row);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight),
            area.inner(Margin::new(0, 1)),
            &mut bar,
        );
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
pub(super) mod tests;
