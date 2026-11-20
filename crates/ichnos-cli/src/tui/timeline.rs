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
use crate::describe::{owner_chain, thread};
use crate::doc::clean;
use crate::units::ns;
use ichnos_core::{Inversion, Lane, ThreadPrio, TraceFacts};
use ichnos_kev::ThreadState;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use ratatui::Frame;

/// Lock waits and the inversion interval.
pub(super) const ORANGE: Color = Color::Rgb(232, 102, 42);
/// Columns for the lane labels, such as `high   tid 4 p30`.
const LABEL: usize = 20;

/// A thread's part in an inversion, as a timeline lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Waiter,
    /// The end of the owner chain.
    Owner,
    /// The direct mutex owner, when it was itself waiting on `Owner`.
    Via,
    Medium,
}

impl Role {
    /// The lane label: the priority band the thread stands for.
    pub fn label(self) -> &'static str {
        match self {
            Role::Waiter => "high",
            Role::Owner => "low",
            Role::Via => "holder",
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
        format!("held by owner {} (pid {})", owner_chain(i), i.owner.pid),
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
    let (Some(inv), Some((from, to))) = (app.summary.inversions.get(app.row), app.window()) else {
        return;
    };
    let title = format!(
        " Timeline: inversion {} of {}, {}, window {} ",
        app.row + 1,
        app.summary.inversions.len(),
        ns(inv.duration_ns),
        ns(to - from)
    );
    let block = Block::bordered().title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let threads = app.lane_threads();
    let Some(lanes) = lanes else {
        let upto = ns(app.summary.trace.since_start(to));
        let text = format!("loading: reading the trace up to {upto} after its start");
        frame.render_widget(Paragraph::new(text), inner);
        return;
    };
    // bars grow to three rows when the terminal has room; one row of notes
    let fixed = 3 + 1 + 2 + 1 + 1;
    let room = inner.height.saturating_sub(fixed) / (threads.len() as u16).max(1);
    let height = room.saturating_sub(1).clamp(1, 3);
    let [head, _, body, axis_area, _, legend_area] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Length(threads.len() as u16 * (height + 1)),
        Constraint::Length(2),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(inner);
    let mut words = detail(inv, &app.summary.trace);
    words.truncate(3);
    frame.render_widget(Paragraph::new(words.join("\n")), head);
    let scale = Scale {
        from,
        to,
        width: usize::from(inner.width).saturating_sub(LABEL).max(1),
    };
    let rows = lane_rows(&threads, lanes, scale, height);
    frame.render_widget(Paragraph::new(rows), body);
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

/// Each lane as `height` bar rows, labelled on the middle one, then a row of notes.
fn lane_rows(
    threads: &[(Role, ThreadPrio)],
    lanes: &[Lane],
    scale: Scale,
    height: u16,
) -> Vec<Line<'static>> {
    let mut rows = Vec::new();
    for ((role, t), lane) in threads.iter().zip(lanes) {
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
        for y in 0..height {
            let left = if y == height / 2 {
                label.clone()
            } else {
                pad()
            };
            rows.push(row(left, bar.clone()));
        }
        rows.push(row(pad(), scale.notes(&lane.segments, &states)));
    }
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
    use ThreadState::*;
    match state {
        Running => ('█', Style::new().fg(Color::Green)),
        Ready => ('░', Style::new().fg(Color::White)),
        Mutex | MuonMutex | Sem | Condvar | RwlockRead | RwlockWrite => {
            ('▓', Style::new().fg(ORANGE))
        }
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
