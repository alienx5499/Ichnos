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

//! The trace map under the inversions table: one bar per column across
//! the whole trace, placed where an inversion started and as tall as its
//! duration against the worst one. The selected inversion is orange.

use super::app::App;
use super::scale::{runs, Cell, Scale};
use super::timeline::ORANGE;
use crate::units::ns;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use ratatui::Frame;

/// The map's rows: borders, the bars and the time labels.
pub(super) const HEIGHT: u16 = BARS + 3;
const BARS: u16 = 3;
/// A cell filled from the bottom in eighths.
const EIGHTHS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// Per column, the position in `spans` (`(start_ns, duration_ns)`) of the
/// longest inversion starting there.
pub(super) fn bucket(spans: &[(u64, u64)], scale: Scale) -> Vec<Option<usize>> {
    let mut columns: Vec<Option<usize>> = vec![None; scale.width];
    for (k, &(start, duration)) in spans.iter().enumerate() {
        let column = &mut columns[scale.col(start)];
        if column.map_or(true, |j| spans[j].1 < duration) {
            *column = Some(k);
        }
    }
    columns
}

/// The entry of the filled column nearest to `x`; the left one on a tie.
pub(super) fn nearest(columns: &[Option<usize>], x: usize) -> Option<usize> {
    columns
        .iter()
        .enumerate()
        .filter_map(|(c, k)| k.map(|k| (c.abs_diff(x), k)))
        .min_by_key(|&(distance, _)| distance)
        .map(|(_, k)| k)
}

/// The shown inversions as `(start_ns, duration_ns)`, in row order, and
/// the trace mapped onto `width` columns.
fn spans(app: &App, width: u16) -> (Vec<(u64, u64)>, Scale) {
    let s = &app.summary;
    let spans = (0..app.rows())
        .filter_map(|r| app.visible_at(r))
        .map(|k| (s.inversions[k].start_ns, s.inversions[k].duration_ns))
        .collect();
    let scale = Scale {
        from: s.trace.start_ns,
        to: s.trace.end_ns,
        width: usize::from(width).max(1),
    };
    (spans, scale)
}

/// The row to select for a click at column `x` on the map drawn in `area`.
pub(super) fn click(app: &App, area: Rect, x: u16) -> Option<usize> {
    let inner = Block::bordered().inner(area);
    if !(inner.left()..inner.right()).contains(&x) {
        return None;
    }
    let (spans, scale) = spans(app, inner.width);
    nearest(&bucket(&spans, scale), usize::from(x - inner.x))
}

pub(super) fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let block = Block::bordered().title(" Trace map: start and duration (click selects) ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let (spans, scale) = spans(app, inner.width);
    let mut columns = bucket(&spans, scale);
    // the selected one shows even when a longer one starts in its column
    let selected = spans.get(app.row).map(|&(start, _)| scale.col(start));
    if let Some(c) = selected {
        columns[c] = Some(app.row);
    }
    let worst = app.summary.inversions.iter().map(|i| i.duration_ns).max();
    let eighths = |k: usize| level(spans[k].1, worst.unwrap_or(1));
    let mut lines: Vec<Line> = (0..BARS)
        .map(|y| {
            let cells = columns.iter().enumerate().map(|(c, k)| {
                let fill = k.map_or(0, |k| eighths(k).saturating_sub((BARS - 1 - y) * 8));
                let color = if Some(c) == selected {
                    ORANGE
                } else {
                    Color::DarkGray
                };
                (EIGHTHS[usize::from(fill.min(8))], Style::new().fg(color))
            });
            line(&cells.collect::<Vec<Cell>>())
        })
        .collect();
    lines.push(labels(app, inner.width));
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Eighths of the bar rows `duration` fills, at least one.
fn level(duration: u64, worst: u64) -> u16 {
    let full = u128::from(BARS * 8);
    let eighths = (u128::from(duration) * full).div_ceil(u128::from(worst.max(1)));
    eighths.clamp(1, full) as u16
}

fn line(cells: &[Cell]) -> Line<'static> {
    let spans = runs(cells, |a, b| a.1 == b.1)
        .into_iter()
        .map(|run| Span::styled(run.iter().map(|c| c.0).collect::<String>(), run[0].1));
    Line::from(spans.collect::<Vec<_>>())
}

/// The trace start at the left, its length at the right.
fn labels(app: &App, width: u16) -> Line<'static> {
    let trace = &app.summary.trace;
    let (start, end) = (ns(0), ns(trace.since_start(trace.end_ns)));
    let gap = usize::from(width).saturating_sub(start.len() + end.len());
    let text = format!("{start}{}{end}", " ".repeat(gap));
    Line::styled(text, Style::new().fg(Color::DarkGray))
}

#[cfg(test)]
#[path = "trace_map_tests.rs"]
mod tests;
