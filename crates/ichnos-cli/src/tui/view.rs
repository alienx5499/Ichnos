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
use crate::doc::clean;
use crate::units::ns;
use ichnos_core::{Status, ThreadPrio};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{
    Bar, BarChart, BarGroup, Block, Paragraph, Row, Table, TableState, Tabs, Wrap,
};
use ratatui::Frame;

const KEYS: &str = " Tab/1-4 switch   j/k move   Enter detail   q quit";

pub fn draw(frame: &mut Frame, app: &App) {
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
        Tab::Inversions => inversions(frame, body, app),
        Tab::Latency => latency(frame, body, app),
        Tab::Threads => threads(frame, body, app),
        Tab::Gate => gate(frame, body, app),
    }
    frame.render_widget(
        Paragraph::new(KEYS).style(Style::new().fg(Color::DarkGray)),
        foot,
    );
}

fn thread(t: &ThreadPrio) -> String {
    format!("tid {} prio {}", t.tid, t.priority)
}

fn inversions(frame: &mut Frame, area: Rect, app: &App) {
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
            ns(i.start_ns.saturating_sub(s.trace.start_ns)),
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
        let lines = [
            format!(
                "waiter {} (pid {}) blocked {} on mutex {:#x}",
                thread(&i.waiter),
                i.waiter.pid,
                ns(i.duration_ns),
                i.sync_p
            ),
            format!("held by owner {} (pid {})", thread(&i.owner), i.owner.pid),
            format!(
                "while medium {} (pid {}) ran on cpu {}",
                thread(&i.medium),
                i.medium.pid,
                i.cpu
            ),
            format!("medium threads ran {} in total", ns(i.medium_ns)),
            format!(
                "starts {} after trace start",
                ns(i.start_ns.saturating_sub(s.trace.start_ns))
            ),
        ];
        let text: Vec<Line> = lines.iter().map(|l| Line::from(clean(l))).collect();
        frame.render_widget(
            Paragraph::new(text).block(Block::bordered().title(" Detail (Esc closes) ")),
            area,
        );
    }
}

fn latency(frame: &mut Frame, area: Rect, app: &App) {
    let m = &app.summary.markers;
    let title = format!(
        "Marker latency: {} loops, {} deadline misses",
        m.loops, m.deadline_misses
    );
    let stats = app.latency();
    if stats.is_empty() {
        let text = "no latency markers in this trace";
        frame.render_widget(
            Paragraph::new(text).block(Block::bordered().title(title)),
            area,
        );
        return;
    }
    let [top, chart] = Layout::vertical([
        Constraint::Length(stats.len() as u16 + 3),
        Constraint::Min(0),
    ])
    .areas(area);
    let rows = stats.iter().map(|(name, st)| {
        vec![
            name.to_string(),
            st.count.to_string(),
            ns(st.p50_ns),
            ns(st.p90_ns),
            ns(st.p99_ns),
            ns(st.max_ns),
        ]
    });
    let header = ["metric", "count", "p50", "p90", "p99", "max"];
    grid(frame, top, &title, &header, rows.collect(), app.row);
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

fn threads(frame: &mut Frame, area: Rect, app: &App) {
    let opt = |v: Option<u32>| v.map_or("-".into(), |v| v.to_string());
    let rows = app.summary.threads.iter().map(|t| {
        vec![
            t.pid.to_string(),
            t.tid.to_string(),
            t.name.clone().unwrap_or_default(),
            opt(t.priority),
            opt(t.policy),
            t.wakeup.as_ref().map_or("-".into(), |w| ns(w.p50_ns)),
            t.wakeup.as_ref().map_or("-".into(), |w| ns(w.max_ns)),
        ]
    });
    let title = format!("Threads: {}", app.summary.threads.len());
    let header = [
        "pid",
        "tid",
        "name",
        "prio",
        "policy",
        "wakeup p50",
        "wakeup max",
    ];
    grid(frame, area, &title, &header, rows.collect(), app.row);
}

fn gate(frame: &mut Frame, area: Rect, app: &App) {
    let Some(lines) = &app.gate else {
        let text = "no gate: run with --compare <trace> or --baseline <json>";
        frame.render_widget(
            Paragraph::new(text).block(Block::bordered().title("Gate")),
            area,
        );
        return;
    };
    let failed = lines.iter().filter(|l| l.failed()).count();
    let title = match failed {
        0 => "Gate: PASS".to_string(),
        n => format!("Gate: FAIL, {n} of {} checks failed", lines.len()),
    };
    let rows = lines.iter().map(|l| {
        let status = match l.status {
            Status::Pass => "pass",
            Status::Fail => "FAIL",
            Status::Skip => "skip",
        };
        vec![status.into(), l.name.into(), l.message.clone()]
    });
    // the detail column is cut at the screen edge; the selected one wraps below
    let [top, bottom] = Layout::vertical([Constraint::Min(0), Constraint::Length(5)]).areas(area);
    let header = ["result", "check", "detail"];
    grid(frame, top, &title, &header, rows.collect(), app.row);
    if let Some(line) = lines.get(app.row) {
        frame.render_widget(
            Paragraph::new(clean(&line.message))
                .wrap(Wrap { trim: true })
                .block(Block::bordered().title(format!(" {} ", line.name))),
            bottom,
        );
    }
}

/// A bordered table with columns as wide as their widest cell and the
/// selected row highlighted; rows reading `FAIL` in the first cell are red.
fn grid(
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
