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

//! Viewer state and key handling, without a terminal.

use super::search::SearchText;
use super::timeline::Role;
use super::trace_map::MapCache;
use crate::describe::marker_stats;
use crate::gate::Line;
use ichnos_core::{Stats, Summary, ThreadPrio};
use ratatui::crossterm::event::KeyCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Inversions,
    Latency,
    Threads,
    Gate,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Inversions, Tab::Latency, Tab::Threads, Tab::Gate];

    pub fn title(self) -> &'static str {
        match self {
            Tab::Inversions => "Inversions",
            Tab::Latency => "Latency",
            Tab::Threads => "Threads",
            Tab::Gate => "Gate",
        }
    }

    /// The tab bar text, such as `1 Inversions`.
    pub fn label(self) -> String {
        format!("{} {}", self.index() + 1, self.title())
    }

    fn index(self) -> usize {
        Tab::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
}

/// What the body of the Inversions tab shows; other tabs show their table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Table,
    /// The table with the selected inversion's detail below it.
    Detail,
    /// The selected inversion's timeline.
    Timeline,
}

/// What takes the keys before the pane does, until it is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    None,
    /// The `/` filter input; it takes the keys until Enter or Esc.
    Filter,
    /// The key help popup.
    Help,
}

pub struct App {
    /// The trace path, shown in the header.
    pub title: String,
    /// Set once by `new`, which builds the search text from it.
    pub summary: Summary,
    /// Gate checks when a baseline or a second trace was given.
    pub gate: Option<Vec<Line>>,
    pub tab: Tab,
    /// Selected row of the current tab's table.
    pub row: usize,
    pub pane: Pane,
    pub overlay: Overlay,
    /// Each step in halves the timeline window, each step out doubles it.
    pub zoom: i8,
    /// The `/` filter text; Inversions and Threads show the rows holding it.
    pub filter: String,
    /// Cached summary indices matching `filter` when `filter` is non-empty.
    pub(super) filtered: Vec<usize>,
    pub(super) search: SearchText,
    pub(super) map: MapCache,
    /// Table rows on screen, the step of PageUp and PageDown; the event
    /// loop sets it from the terminal size.
    pub page: usize,
    pub quit: bool,
}

/// Smallest padding each side of an inversion in its timeline window.
const MIN_PAD_NS: u64 = 2_000_000;

impl App {
    pub fn new(title: String, summary: Summary, gate: Option<Vec<Line>>) -> Self {
        Self {
            title,
            search: SearchText::new(&summary),
            map: MapCache::default(),
            summary,
            gate,
            tab: Tab::Inversions,
            row: 0,
            pane: Pane::Table,
            overlay: Overlay::None,
            zoom: 0,
            filter: String::new(),
            filtered: Vec::new(),
            page: 1,
            quit: false,
        }
    }

    /// The selected inversion's timeline window `(from_ns, to_ns)`: the
    /// inversion with a quarter of its duration (at least 2 ms) each side,
    /// then zoomed around its middle.
    pub fn window(&self) -> Option<(u64, u64)> {
        let (_, inv) = self.inversion()?;
        let half = inv.duration_ns / 2 + (inv.duration_ns / 4).max(MIN_PAD_NS);
        let half = match self.zoom {
            z @ 0.. => half >> z,
            // a shift would drop the high bits silently
            z => half.saturating_mul(1 << -z),
        };
        let mid = inv.start_ns.saturating_add(inv.duration_ns / 2);
        Some((mid.saturating_sub(half), mid.saturating_add(half.max(1))))
    }

    /// The timeline's lanes: role and thread, waiter first.
    pub fn lane_threads(&self) -> Vec<(Role, ThreadPrio)> {
        let Some((_, i)) = self.inversion() else {
            return Vec::new();
        };
        let roles = [
            (Role::Waiter, Some(i.waiter)),
            (Role::Low, Some(i.blocker())),
            (Role::Owner, i.chain_end.map(|_| i.owner)),
            (Role::Medium, Some(i.medium)),
        ];
        roles
            .into_iter()
            .filter_map(|(role, t)| t.map(|t| (role, t)))
            .collect()
    }

    /// The marker statistics this trace has, in display order.
    pub fn latency(&self) -> Vec<(&'static str, &Stats)> {
        marker_stats(&self.summary.markers)
    }

    pub fn rows(&self) -> usize {
        if self.is_filtered() {
            self.filtered.len()
        } else {
            self.raw_rows()
        }
    }

    /// Opens `tab` at its first row, as a click on its title does.
    pub fn switch(self, tab: Tab) -> Self {
        Self {
            tab,
            row: 0,
            pane: Pane::Table,
            overlay: Overlay::None,
            filter: String::new(),
            filtered: Vec::new(),
            ..self
        }
    }

    /// The state after one key press.
    pub fn key(self, code: KeyCode) -> Self {
        match self.overlay {
            Overlay::Help => return self.help_key(code),
            Overlay::Filter => return self.search_key(code),
            Overlay::None => {}
        }
        let next = |step: usize| Tab::ALL[(self.tab.index() + step) % Tab::ALL.len()];
        match code {
            KeyCode::Char('?') => Self {
                overlay: Overlay::Help,
                ..self
            },
            KeyCode::Char('/') if self.searchable() => Self {
                overlay: Overlay::Filter,
                ..self
            },
            KeyCode::Esc if self.pane != Pane::Table => Self {
                pane: Pane::Table,
                ..self
            },
            KeyCode::Esc if !self.filter.is_empty() => self.cleared(),
            KeyCode::Char('q') | KeyCode::Esc => Self { quit: true, ..self },
            KeyCode::Tab => {
                let tab = next(1);
                self.switch(tab)
            }
            KeyCode::BackTab => {
                let tab = next(Tab::ALL.len() - 1);
                self.switch(tab)
            }
            KeyCode::Char(c @ '1'..='4') => {
                let tab = Tab::ALL[c as usize - '1' as usize];
                self.switch(tab)
            }
            _ => self.inversion_key(code),
        }
    }

    /// Keys while the help is open: only closing it or quitting.
    fn help_key(self, code: KeyCode) -> Self {
        match code {
            KeyCode::Char('?') | KeyCode::Esc => Self {
                overlay: Overlay::None,
                ..self
            },
            KeyCode::Char('q') => Self { quit: true, ..self },
            _ => self,
        }
    }

    /// The Timeline, detail and zoom keys, then the row keys.
    fn inversion_key(self, code: KeyCode) -> Self {
        let inversions = self.tab == Tab::Inversions && self.rows() > 0;
        let timeline = self.pane == Pane::Timeline;
        match code {
            KeyCode::Enter | KeyCode::Char('t') if inversions => Self {
                pane: Pane::Timeline,
                ..self
            },
            KeyCode::Char('d') if inversions && !timeline => Self {
                pane: match self.pane {
                    Pane::Detail => Pane::Table,
                    _ => Pane::Detail,
                },
                ..self
            },
            KeyCode::Char('+' | '=') if timeline => Self {
                zoom: (self.zoom + 1).min(4),
                ..self
            },
            KeyCode::Char('-') if timeline => Self {
                zoom: (self.zoom - 1).max(-3),
                ..self
            },
            _ => self.row_key(code),
        }
    }

    /// Moves the selection; Left and Right step through inversions in the
    /// Timeline.
    fn row_key(self, code: KeyCode) -> Self {
        let last = self.rows().saturating_sub(1);
        let page = self.page.max(1);
        let row = match code {
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Right => self.row + 1,
            KeyCode::Up | KeyCode::Char('k') | KeyCode::Left => self.row.saturating_sub(1),
            KeyCode::PageDown => self.row + page,
            KeyCode::PageUp => self.row.saturating_sub(page),
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => return self,
        };
        Self {
            row: row.min(last),
            ..self
        }
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
pub mod tests;
