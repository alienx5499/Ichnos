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

use super::app::{App, Tab};
use super::{tabs, timeline};
use crate::doc::clean;
use ichnos_core::Lane;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, Paragraph, Row, Table, TableState, Tabs};
use ratatui::Frame;

const KEYS: &str = " Tab/1-4 switch   j/k move   Enter/t timeline   d detail   q quit";
const TIMELINE_KEYS: &str = " Left/Right inversion   +/- zoom   Esc back   q quit";

/// `lanes` are the selected inversion's, once read; the timeline shows
/// a loading line until then.
pub fn draw(frame: &mut Frame, app: &App, lanes: Option<&[Lane]>) {
    let [head, body, foot] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    let process = app
        .summary
        .process
        .as_ref()
        .map_or("all processes".into(), |p| {
            format!("pid {} {}", p.pid, p.name.as_deref().unwrap_or("unnamed"))
        });
    let tabs = Tab::ALL
        .iter()
        .enumerate()
        .map(|(i, t)| format!("{} {}", i + 1, t.title()));
    frame.render_widget(
        Tabs::new(tabs)
            .select(Tab::ALL.iter().position(|t| *t == app.tab))
            .highlight_style(Style::new().add_modifier(Modifier::REVERSED))
            .block(Block::bordered().title(clean(&format!(" ichnos: {} ({process}) ", app.title)))),
        head,
    );
    match app.tab {
        Tab::Inversions if app.timeline => timeline::draw(frame, body, app, lanes),
        Tab::Inversions => tabs::inversions::draw(frame, body, app),
        Tab::Latency => tabs::latency::draw(frame, body, app),
        Tab::Threads => tabs::threads::draw(frame, body, app),
        Tab::Gate => tabs::gate::draw(frame, body, app),
    }
    let keys = if app.timeline { TIMELINE_KEYS } else { KEYS };
    frame.render_widget(
        Paragraph::new(keys).style(Style::new().fg(Color::DarkGray)),
        foot,
    );
}
/// A bordered table with columns as wide as their widest cell and the
/// selected row highlighted; rows reading `FAIL` in the first cell are red.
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
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
