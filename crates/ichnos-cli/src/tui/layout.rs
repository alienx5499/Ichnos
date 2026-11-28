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

//! Where each part of the screen goes for a terminal size. Drawing and key
//! handling both read it, so the page size matches what is on screen.

use super::app::{App, Pane, Tab};
use super::{tabs, trace_map};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::widgets::Paragraph;

/// The smallest terminal the screens fit in.
pub const MIN_WIDTH: u16 = 60;
pub const MIN_HEIGHT: u16 = 15;
pub const TOO_SMALL: &str = "terminal too small: need 60x15";
/// The bordered tab bar.
const HEAD: u16 = 3;
/// The key hints.
const FOOT: u16 = 1;
/// A table's borders and header row.
const TABLE_CHROME: u16 = 3;
/// Table rows the inversions table keeps before the trace map hides.
const MAP_MIN_ROWS: u16 = 3;

pub fn too_small(area: Rect) -> bool {
    area.width < MIN_WIDTH || area.height < MIN_HEIGHT
}

/// The tab bar, the tab's body and the key hints.
pub fn screen(area: Rect) -> [Rect; 3] {
    Layout::vertical([
        Constraint::Length(HEAD),
        Constraint::Min(0),
        Constraint::Length(FOOT),
    ])
    .areas(area)
}

/// The tab whose title is at column `x`, row `y` of a terminal of `size`.
/// The tab bar draws each title with a space each side and a one-column
/// divider after it, inside the border.
pub fn tab_at(size: Rect, x: u16, y: u16) -> Option<Tab> {
    let [head, _, _] = screen(size);
    if too_small(size) || y != head.y + 1 {
        return None;
    }
    let mut left = head.x + 1;
    for tab in Tab::ALL {
        let right = left + tab.label().len() as u16 + 2;
        if (left..right).contains(&x) {
            return Some(tab);
        }
        left = right + 1;
    }
    None
}

/// `area` split into the rest and a bottom pane as tall as `pane`'s
/// wrapped text and borders, but at most half of `area`.
pub fn split_bottom(area: Rect, pane: Option<&Paragraph>) -> (Rect, Option<Rect>) {
    let Some(pane) = pane else {
        return (area, None);
    };
    let lines = u16::try_from(pane.line_count(area.width)).unwrap_or(u16::MAX);
    let [top, bottom] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(lines.min(area.height / 2)),
    ])
    .areas(area);
    (top, Some(bottom))
}

/// `area` split into a table of `rows` rows on top and the rest.
pub fn split_table(area: Rect, rows: usize) -> [Rect; 2] {
    let height = u16::try_from(rows)
        .unwrap_or(u16::MAX)
        .saturating_add(TABLE_CHROME);
    Layout::vertical([Constraint::Length(height), Constraint::Min(0)]).areas(area)
}

/// `area` split into the inversions table, as tall as its rows or all the
/// room left, and the trace map right under it. The map is left out when
/// the table would keep fewer than `MAP_MIN_ROWS` rows or there is nothing
/// to plot.
fn split_map(area: Rect, app: &App) -> (Rect, Option<Rect>) {
    let room = TABLE_CHROME + MAP_MIN_ROWS + trace_map::HEIGHT;
    if app.summary.inversions.is_empty() || area.height < room {
        return (area, None);
    }
    let [table, _] = split_table(area, app.rows());
    let height = table.height.min(area.height - trace_map::HEIGHT);
    let [table, map, _] = Layout::vertical([
        Constraint::Length(height),
        Constraint::Length(trace_map::HEIGHT),
        Constraint::Min(0),
    ])
    .areas(area);
    (table, Some(map))
}

/// The Inversions tab's table, trace map and detail pane within the body.
pub fn inversion_areas(body: Rect, app: &App) -> (Rect, Option<Rect>, Option<Rect>) {
    let (rest, detail) = split_bottom(body, tabs::inversions::pane(app).as_ref());
    let (table, map) = split_map(rest, app);
    (table, map, detail)
}

/// The trace map on a terminal of `size`, when the Inversions table shows it.
pub fn map(size: Rect, app: &App) -> Option<Rect> {
    let [_, body, _] = screen(size);
    let table = app.tab == Tab::Inversions && app.pane != Pane::Timeline && !too_small(size);
    table.then(|| inversion_areas(body, app).1).flatten()
}

/// The current tab's table within the body.
pub fn table(body: Rect, app: &App) -> Rect {
    match app.tab {
        Tab::Inversions => inversion_areas(body, app).0,
        Tab::Latency => split_table(body, app.latency().len())[0],
        Tab::Threads => body,
        Tab::Gate => split_bottom(body, tabs::gate::pane(app).as_ref()).0,
    }
}

/// The table rows on screen for a terminal of `size`: the page step.
pub fn page(size: Rect, app: &App) -> usize {
    let [_, body, _] = screen(size);
    visible_rows(table(body, app)).max(1)
}

/// Table rows that fit in a bordered table of `area`.
pub fn visible_rows(area: Rect) -> usize {
    usize::from(area.height.saturating_sub(TABLE_CHROME))
}
