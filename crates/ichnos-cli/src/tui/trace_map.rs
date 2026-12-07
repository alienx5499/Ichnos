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

use super::app::{App, Tab};
use super::scale::{Cell, Scale};
use super::timeline::ORANGE;
use crate::units::ns;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use ratatui::Frame;
use std::cell::RefCell;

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
        if column.is_none_or(|j| spans[j].1 < duration) {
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
/// the longest per column, for one tab, filter and width.
#[derive(Debug)]
struct Columns {
    tab: Tab,
    filter: String,
    width: u16,
    spans: Vec<(u64, u64)>,
    columns: Vec<Option<usize>>,
    /// The longest inversion of the trace, the full bar height.
    worst: u64,
}

/// The last [`Columns`], kept between draws: the map redraws on every key
/// and click, and only a filter, tab or width change moves its bars.
#[derive(Debug, Default)]
pub(super) struct MapCache(RefCell<Option<Columns>>);

/// The trace mapped onto `width` columns.
fn scale(app: &App, width: u16) -> Scale {
    Scale {
        from: app.summary.trace.start_ns,
        to: app.summary.trace.end_ns,
        width: usize::from(width).max(1),
    }
}

/// Runs `f` on the shown spans and their columns at `width`, built only
/// when the cached ones were for another tab, filter or width.
fn with_columns<R>(
    app: &App,
    width: u16,
    f: impl FnOnce(&[(u64, u64)], &[Option<usize>], Scale) -> R,
) -> R {
    with_cache(app, width, |c, scale| f(&c.spans, &c.columns, scale))
}

/// Runs `f` on the cached [`Columns`] at `width`, rebuilt as in [`with_columns`].
fn with_cache<R>(app: &App, width: u16, f: impl FnOnce(&Columns, Scale) -> R) -> R {
    let scale = scale(app, width);
    let mut cache = app.map.0.borrow_mut();
    let fresh = |c: &Columns| c.tab == app.tab && c.width == width && c.filter == app.filter;
    let cached = match cache.take() {
        Some(c) if fresh(&c) => c,
        _ => {
            let s = &app.summary;
            let spans: Vec<(u64, u64)> = (0..app.rows())
                .filter_map(|r| app.visible_at(r))
                .map(|k| (s.inversions[k].start_ns, s.inversions[k].duration_ns))
                .collect();
            Columns {
                tab: app.tab,
                filter: app.filter.clone(),
                width,
                columns: bucket(&spans, scale),
                spans,
                // the summary keeps the longest inversion; 1 avoids a zero scale when there is none
                worst: if s.inversions.is_empty() {
                    1
                } else {
                    s.inversion_totals.max_ns
                },
            }
        }
    };
    let out = f(&cached, scale);
    *cache = Some(cached);
    out
}

/// The row to select for a click at column `x` on the map drawn in `area`.
pub(super) fn click(app: &App, area: Rect, x: u16) -> Option<usize> {
    let inner = Block::bordered().inner(area);
    if !(inner.left()..inner.right()).contains(&x) {
        return None;
    }
    with_columns(app, inner.width, |_, columns, _| {
        nearest(columns, usize::from(x - inner.x))
    })
}

pub(super) fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let block = Block::bordered().title(" Trace map: start and duration (click selects) ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut lines = with_cache(app, inner.width, |c, scale| bar_rows(app, c, scale));
    lines.push(labels(app, inner.width));
    frame.render_widget(Paragraph::new(lines), inner);
}

/// The bar rows, the selected inversion orange in its column even when a
/// longer one starts there.
fn bar_rows(app: &App, c: &Columns, scale: Scale) -> Vec<Line<'static>> {
    let (spans, columns) = (&c.spans, &c.columns);
    let selected = spans.get(app.row).map(|&(start, _)| scale.col(start));
    let eighths = |k: usize| level(spans[k].1, c.worst);
    (0..BARS)
        .map(|y| {
            let cells = columns.iter().enumerate().map(|(c, &k)| {
                let k = if Some(c) == selected {
                    Some(app.row)
                } else {
                    k
                };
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
        .collect()
}

/// Eighths of the bar rows `duration` fills, at least one.
fn level(duration: u64, worst: u64) -> u16 {
    let full = u128::from(BARS * 8);
    let eighths = (u128::from(duration) * full).div_ceil(u128::from(worst.max(1)));
    eighths.clamp(1, full) as u16
}

fn line(cells: &[Cell]) -> Line<'static> {
    let spans = cells
        .chunk_by(|a, b| a.1 == b.1)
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
