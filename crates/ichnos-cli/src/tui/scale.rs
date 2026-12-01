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

//! Time to terminal columns for the Timeline view: which state each column
//! shows, the notes under a lane and the time axis.

use super::timeline::ORANGE;
use crate::units::{ms, ns};
use ichnos_core::{Inversion, Segment};
use ichnos_kev::ThreadState;
use ratatui::style::{Color, Modifier, Style};

/// One cell of a drawn row.
pub(super) type Cell = (char, Style);

/// Maps the window `[from, to]` onto `width` columns.
#[derive(Clone, Copy)]
pub(super) struct Scale {
    pub from: u64,
    pub to: u64,
    pub width: usize,
}

impl Scale {
    fn span(self) -> u64 {
        (self.to - self.from).max(1)
    }

    /// The column of time `t`, clamped to the lane.
    pub fn col(self, t: u64) -> usize {
        let off = u128::from(t.clamp(self.from, self.to) - self.from);
        let col = off * self.width as u128 / u128::from(self.span());
        (col as usize).min(self.width - 1)
    }

    /// Each column's state: the one that covers most of its time.
    /// `segments` are sorted in time order without overlap, so a monotonic
    /// cursor sweeps across them in O(log S + W + S_window).
    pub fn states(self, segments: &[Segment]) -> Vec<Option<ThreadState>> {
        let at = |x: usize| {
            self.from + (u128::from(self.span()) * x as u128 / self.width as u128) as u64
        };
        let mut head = segments.partition_point(|s| s.end_ns <= at(0));
        (0..self.width)
            .map(|x| {
                let (t0, t1) = (at(x), at(x + 1).max(at(x) + 1));
                while head < segments.len() && segments[head].end_ns <= t0 {
                    head += 1;
                }
                let mut best: Option<(u64, ThreadState)> = None;
                for seg in &segments[head..] {
                    if seg.start_ns >= t1 {
                        break;
                    }
                    let overlap = seg.end_ns.min(t1) - seg.start_ns.max(t0);
                    // >= keeps the last segment on a tie, matching Iterator::max_by_key
                    if best.map_or(true, |(b, _)| overlap >= b) {
                        best = Some((overlap, seg.state));
                    }
                }
                best.map(|(_, state)| state)
            })
            .collect()
    }

    /// Under a lane: priority changes, then the name of each drawn run of
    /// one state where it fits.
    pub fn notes(self, segments: &[Segment], states: &[Option<ThreadState>]) -> Vec<Cell> {
        let mut cells = vec![(' ', Style::new()); self.width];
        let changes = segments
            .windows(2)
            .filter_map(|w| match (w[0].priority, w[1].priority) {
                (Some(a), Some(b)) if a != b => {
                    let arrow = if b > a { '↑' } else { '↓' };
                    Some((w[1].start_ns, format!("{arrow}p{b}")))
                }
                _ => None,
            });
        let marker = Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD);
        for (t, text) in changes {
            put(&mut cells, self.col(t), &text, marker);
        }
        let dim = Style::new().fg(Color::DarkGray);
        let mut x = 0;
        for run in runs(states, |a, b| a == b) {
            if let Some(state) = run[0] {
                let name = state.name().to_lowercase();
                if run.len() > name.len() {
                    put(&mut cells, x, &name, dim);
                }
            }
            x += run.len();
        }
        cells
    }

    /// The axis line with ticks and the inversion bracketed, and the tick
    /// labels in ms from the window start below it.
    pub fn axis(self, inv: &Inversion) -> (Vec<Cell>, Vec<Cell>) {
        let dim = Style::new().fg(Color::DarkGray);
        let mut line = vec![('─', dim); self.width];
        let mut labels = vec![(' ', Style::new()); self.width];
        let step = tick_step(self.span() * 10 / self.width as u64);
        let decimals = match step {
            1_000_000.. => 0,
            100_000.. => 1,
            _ => 2,
        };
        let (a, b) = (
            self.col(inv.start_ns),
            self.col(inv.start_ns + inv.duration_ns),
        );
        let band = Style::new().fg(ORANGE).add_modifier(Modifier::BOLD);
        line[a..=b].fill(('━', band));
        let mut free = 0;
        for k in 0..=self.span() / step {
            let x = self.col(self.from + k * step);
            line[x].0 = if (a..=b).contains(&x) { '┿' } else { '┬' };
            let unit = if k == 0 { " ms" } else { "" };
            let text = format!("{:.*}{unit}", decimals, ms(k * step));
            if x >= free && put(&mut labels, x, &text, dim) {
                free = x + text.chars().count() + 1;
            }
        }
        line[a] = ('[', band);
        line[b] = (']', band);
        let text = format!(" {} ", ns(inv.duration_ns));
        let len = text.chars().count();
        if b - a > len + 1 {
            put(&mut line, a + (b - a + 1 - len) / 2, &text, band);
        }
        (line, labels)
    }
}

/// `items` cut into runs of neighbours that `same` holds for; slice
/// `chunk_by` needs Rust 1.77, above this crate's minimum.
pub(super) fn runs<T>(items: &[T], same: impl Fn(&T, &T) -> bool) -> Vec<&[T]> {
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..=items.len() {
        if i == items.len() || !same(&items[i - 1], &items[i]) {
            out.push(&items[start..i]);
            start = i;
        }
    }
    out
}

/// Writes `text` from column `x` when it fits and the cells are blank or
/// the inversion band; returns whether it did.
fn put(cells: &mut [Cell], x: usize, text: &str, style: Style) -> bool {
    let len = text.chars().count();
    let Some(target) = cells.get_mut(x..x + len) else {
        return false;
    };
    if target.iter().any(|c| !matches!(c.0, ' ' | '━' | '┿')) {
        return false;
    }
    for (cell, ch) in target.iter_mut().zip(text.chars()) {
        *cell = (ch, style);
    }
    true
}

/// The smallest 1, 2 or 5 times a power of ten nanoseconds at least `raw`.
fn tick_step(raw: u64) -> u64 {
    let mut base = 1_000;
    loop {
        for m in [1, 2, 5] {
            if base * m >= raw {
                return base * m;
            }
        }
        base *= 10;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ThreadState::{Ready, Running};

    fn seg(start_ns: u64, end_ns: u64, state: ThreadState, priority: u32) -> Segment {
        let priority = Some(priority);
        Segment {
            start_ns,
            end_ns,
            state,
            priority,
            cpu: 0,
        }
    }

    #[test]
    fn a_boost_is_marked_where_it_happens() {
        let scale = Scale {
            from: 0,
            to: 400,
            width: 40,
        };
        let lane = [seg(0, 200, Ready, 10), seg(200, 400, Running, 30)];
        let states = scale.states(&lane);
        assert_eq!(states[19], Some(Ready));
        assert_eq!(states[20], Some(Running));
        let notes: String = scale.notes(&lane, &states).iter().map(|c| c.0).collect();
        assert_eq!(notes.trim_end(), "ready               ↑p30");
    }

    #[test]
    fn ticks_and_runs() {
        assert_eq!(tick_step(1), 1_000);
        assert_eq!(tick_step(3_000_000), 5_000_000);
        assert_eq!(tick_step(5_000_001), 10_000_000);
        let lens: Vec<usize> = runs(&[1, 1, 2, 3, 3, 3], |a, b| a == b)
            .iter()
            .map(|r| r.len())
            .collect();
        assert_eq!(lens, [2, 1, 3]);
        assert!(runs(&[0u8; 0], |a, b| a == b).is_empty());
    }

    #[test]
    fn states_sweep_matches_linear_overlap_on_ties_and_gaps() {
        let scale = Scale {
            from: 100,
            to: 500,
            width: 40,
        };
        let lane = [
            seg(0, 100, Ready, 10),
            seg(100, 105, Ready, 10),
            seg(105, 110, Running, 10),
            seg(150, 350, ThreadState::Mutex, 20),
            seg(490, 600, Running, 10),
        ];
        let at = |x: usize| 100 + (400 * x as u64) / 40;
        let expected: Vec<Option<ThreadState>> = (0..scale.width)
            .map(|x| {
                let (t0, t1) = (at(x), at(x + 1).max(at(x) + 1));
                lane.iter()
                    .filter(|s| s.start_ns < t1 && s.end_ns > t0)
                    .max_by_key(|s| s.end_ns.min(t1) - s.start_ns.max(t0))
                    .map(|s| s.state)
            })
            .collect();
        assert_eq!(scale.states(&lane), expected);
        assert_eq!(scale.states(&[]), vec![None; 40]);
    }
}
