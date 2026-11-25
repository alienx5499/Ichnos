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

//! The Timeline view: one lane per thread of the selected inversion, its
//! states drawn across the window, over a time axis marking the inversion.

use super::app::App;
use super::scale::{runs, Cell, Scale};
use crate::describe::{chain_suffix, thread};
use crate::doc::clean;
use crate::units::ns;
use ichnos_core::{Inversion, Lane, ThreadPrio, TraceFacts};
use ichnos_kev::ThreadState;
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use ratatui::Frame;

/// Lock waits and the inversion interval.
pub(super) const ORANGE: Color = Color::Rgb(232, 102, 42);
/// Columns for the lane labels, such as `high   tid 4 p30`.
const LABEL: usize = 20;
/// The time axis: its line and its labels.
const AXIS: u16 = 2;
const LEGEND: u16 = 1;
/// A blank row under the detail text and another above the legend.
const GAP: u16 = 1;
/// The row naming the states under each lane's bar.
const NOTES: u16 = 1;
/// Taller bars stop reading as lanes; spare rows go between them instead.
const MAX_BAR: u16 = 8;
/// Bar rows each lane keeps before the detail text drops to `SHORT_HEAD` lines.
const FULL_BAR: u16 = 3;
const SHORT_HEAD: u16 = 3;
/// Every row of the view besides the detail text and the lanes.
const AROUND: u16 = GAP + AXIS + GAP + LEGEND;

/// A thread's part in an inversion, as a timeline lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Waiter,
    /// The thread the wait depended on: the end of the owner chain.
    Low,
    /// The mutex owner, when it was itself waiting on `Low`.
    Owner,
    Medium,
}

impl Role {
    /// The lane label: the priority band the thread stands for.
    pub fn label(self) -> &'static str {
        match self {
            Role::Waiter => "high",
            Role::Low => "low",
            Role::Owner => "owner",
            Role::Medium => "medium",
        }
    }
}

/// The selected inversion in words, as the detail pane shows it.
pub(super) fn detail(i: &Inversion, trace: &TraceFacts) -> Vec<String> {
    let lines = [
        format!(
            "waiter {} (pid {}) blocked {} on mutex {:#x}",
            thread(&i.waiter),
            i.waiter.pid,
            ns(i.duration_ns),
            i.sync_p
        ),
        format!(
            "held by owner {} (pid {}){}",
            thread(&i.owner),
            i.owner.pid,
            chain_suffix(i)
        ),
        format!(
            "while medium {} (pid {}) ran on cpu {}",
            thread(&i.medium),
            i.medium.pid,
            i.cpu
        ),
        format!("medium threads ran {} in total", ns(i.medium_ns)),
        format!(
            "starts {} after trace start",
            ns(trace.since_start(i.start_ns))
        ),
    ];
    lines.iter().map(|l| clean(l)).collect()
}

pub(super) fn draw(frame: &mut Frame, area: Rect, app: &App, lanes: Option<&[Lane]>) {
    let (Some((_, inv)), Some((from, to))) = (app.inversion(), app.window()) else {
        return;
    };
    let title = format!(
        " Timeline: inversion {} of {}, {}, window {} ",
        app.row + 1,
        app.rows(),
        ns(inv.duration_ns),
        ns(to - from)
    );
    let block = Block::bordered().title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let Some(lanes) = lanes else {
        let upto = ns(app.summary.trace.since_start(to));
        let text = format!("loading: reading the trace up to {upto} after its start");
        frame.render_widget(Paragraph::new(text), inner);
        return;
    };
    let threads = app.lane_threads();
    let mut words = detail(inv, &app.summary.trace);
    let (head_rows, bar) = fit(inner.height, threads.len(), words.len());
    let [head, _, body, axis_area, _, legend_area] = Layout::vertical([
        Constraint::Length(head_rows),
        Constraint::Length(GAP),
        Constraint::Min(0),
        Constraint::Length(AXIS),
        Constraint::Length(GAP),
        Constraint::Length(LEGEND),
    ])
    .areas(inner);
    words.truncate(usize::from(head_rows));
    frame.render_widget(Paragraph::new(words.join("\n")), head);
    let scale = Scale {
        from,
        to,
        width: usize::from(inner.width).saturating_sub(LABEL).max(1),
    };
    // spare rows go between the lanes; the last one sits on the axis
    let areas = Layout::vertical(vec![Constraint::Length(bar + NOTES); threads.len()])
        .flex(Flex::SpaceBetween)
        .split(body);
    for ((thread, lane), area) in threads.iter().zip(lanes).zip(areas.iter()) {
        let rows = lane_rows(*thread, lane, scale, bar);
        frame.render_widget(Paragraph::new(rows), *area);
    }
    let (line, labels) = scale.axis(inv);
    frame.render_widget(
        Paragraph::new(vec![row(pad(), line), row(pad(), labels)]),
        axis_area,
    );
    frame.render_widget(Paragraph::new(legend()), legend_area);
}

fn pad() -> Span<'static> {
    Span::raw(" ".repeat(LABEL))
}

/// The detail lines and the bar rows per lane that fit in `height` rows:
/// all `detail` lines while each bar keeps `FULL_BAR` rows, else up to
/// `SHORT_HEAD`; the bars take the rest, up to `MAX_BAR`.
fn fit(height: u16, lanes: usize, detail: usize) -> (u16, u16) {
    let lanes = u16::try_from(lanes).unwrap_or(u16::MAX).max(1);
    let detail = u16::try_from(detail).unwrap_or(u16::MAX);
    let need = |bar: u16| AROUND.saturating_add(lanes.saturating_mul(bar + NOTES));
    let head = if height >= detail.saturating_add(need(FULL_BAR)) {
        detail
    } else {
        height.saturating_sub(need(1)).min(SHORT_HEAD).min(detail)
    };
    let room = height.saturating_sub(head + AROUND);
    (head, (room / lanes).saturating_sub(NOTES).clamp(1, MAX_BAR))
}

/// One lane as `height` bar rows, labelled on the middle one, then a row of notes.
fn lane_rows(
    (role, t): (Role, ThreadPrio),
    lane: &Lane,
    scale: Scale,
    height: u16,
) -> Vec<Line<'static>> {
    let label = format!("{:<7}tid {} p{}", role.label(), t.tid, t.priority);
    let label = Span::styled(
        clean(&format!("{label:<w$.w$}", w = LABEL - 1)) + " ",
        Style::new().add_modifier(Modifier::BOLD),
    );
    let states = scale.states(&lane.segments);
    let bar: Vec<Cell> = states
        .iter()
        .map(|s| s.map_or((' ', Style::new()), glyph))
        .collect();
    let mut rows: Vec<Line> = (0..height)
        .map(|y| {
            let left = if y == height / 2 {
                label.clone()
            } else {
                pad()
            };
            row(left, bar.clone())
        })
        .collect();
    rows.push(row(pad(), scale.notes(&lane.segments, &states)));
    rows
}

fn row(label: Span<'static>, cells: Vec<Cell>) -> Line<'static> {
    let mut spans = vec![label];
    // one span per run of equal style keeps the buffer writes few
    for chunk in runs(&cells, |a, b| a.1 == b.1) {
        spans.push(Span::styled(
            chunk.iter().map(|c| c.0).collect::<String>(),
            chunk[0].1,
        ));
    }
    Line::from(spans)
}

fn glyph(state: ThreadState) -> Cell {
    match state {
        ThreadState::Running => ('█', Style::new().fg(Color::Green)),
        ThreadState::Ready => ('░', Style::new().fg(Color::White)),
        s if s.is_sync_object_wait() => ('▓', Style::new().fg(ORANGE)),
        _ => ('·', Style::new().fg(Color::DarkGray)),
    }
}

fn legend() -> Line<'static> {
    let item = |mark: &'static str, style: Style, text: &'static str| {
        [Span::styled(mark, style), Span::raw(text)]
    };
    let dim = Style::new().fg(Color::DarkGray);
    let spans: Vec<Span> = [
        item("█", glyph(ThreadState::Running).1, " running  "),
        item("░", glyph(ThreadState::Ready).1, " ready  "),
        item(
            "▓",
            glyph(ThreadState::Mutex).1,
            " mutex/sem/condvar wait  ",
        ),
        item("·", dim, " other wait  "),
        item("[ ]", Style::new().fg(ORANGE), " inversion  "),
        item("↑p", Style::new().fg(Color::Yellow), " priority change"),
    ]
    .into_iter()
    .flatten()
    .collect();
    Line::from(spans)
}
