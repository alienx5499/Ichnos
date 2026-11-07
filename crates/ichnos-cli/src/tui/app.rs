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

use crate::gate::Line;
use ichnos_core::{Stats, Summary};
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

    fn index(self) -> usize {
        Tab::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
}

pub struct App {
    /// The trace path, shown in the header.
    pub title: String,
    pub summary: Summary,
    /// Gate checks when a baseline or a second trace was given.
    pub gate: Option<Vec<Line>>,
    pub tab: Tab,
    /// Selected row of the current tab's table.
    pub row: usize,
    /// Detail pane open (inversions tab only).
    pub detail: bool,
    pub quit: bool,
}

impl App {
    pub fn new(title: String, summary: Summary, gate: Option<Vec<Line>>) -> Self {
        Self {
            title,
            summary,
            gate,
            tab: Tab::Inversions,
            row: 0,
            detail: false,
            quit: false,
        }
    }

    /// The marker statistics this trace has, in display order.
    pub fn latency(&self) -> Vec<(&'static str, &Stats)> {
        let m = &self.summary.markers;
        [
            ("wake latency", &m.wake_latency),
            ("response", &m.response),
            ("lock wait", &m.lock_wait),
        ]
        .into_iter()
        .filter_map(|(name, stats)| stats.as_ref().map(|s| (name, s)))
        .collect()
    }

    fn rows(&self) -> usize {
        match self.tab {
            Tab::Inversions => self.summary.inversions.len(),
            Tab::Latency => self.latency().len(),
            Tab::Threads => self.summary.threads.len(),
            Tab::Gate => self.gate.as_ref().map_or(0, Vec::len),
        }
    }

    fn switch(self, tab: Tab) -> Self {
        Self {
            tab,
            row: 0,
            detail: false,
            ..self
        }
    }

    /// The state after one key press.
    pub fn key(self, code: KeyCode) -> Self {
        let next = |step: usize| Tab::ALL[(self.tab.index() + step) % Tab::ALL.len()];
        match code {
            KeyCode::Esc if self.detail => Self {
                detail: false,
                ..self
            },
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
            KeyCode::Down | KeyCode::Char('j') => Self {
                row: (self.row + 1).min(self.rows().saturating_sub(1)),
                ..self
            },
            KeyCode::Up | KeyCode::Char('k') => Self {
                row: self.row.saturating_sub(1),
                ..self
            },
            KeyCode::Enter if self.tab == Tab::Inversions && self.rows() > 0 => Self {
                detail: !self.detail,
                ..self
            },
            _ => self,
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::path::Path;

    /// The viewer on fixtures/inversion-bad.kev, without a gate.
    pub fn bad() -> App {
        let path = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/inversion-bad.kev"
        ));
        let summary = crate::load::summarize(path, &Default::default()).unwrap();
        App::new("inversion-bad.kev".into(), summary, None)
    }

    fn press(app: App, keys: &[KeyCode]) -> App {
        keys.iter().fold(app, |app, k| app.key(*k))
    }

    #[test]
    fn tabs_cycle_both_ways_and_by_number() {
        let app = press(bad(), &[KeyCode::Tab, KeyCode::Tab]);
        assert_eq!(app.tab, Tab::Threads);
        let app = press(app, &[KeyCode::BackTab, KeyCode::BackTab, KeyCode::BackTab]);
        assert_eq!(app.tab, Tab::Gate);
        assert_eq!(press(app, &[KeyCode::Char('2')]).tab, Tab::Latency);
    }

    #[test]
    fn rows_stay_in_the_table() {
        let app = press(bad(), &[KeyCode::Up, KeyCode::Char('k')]);
        assert_eq!(app.row, 0);
        let app = press(app, &[KeyCode::Down; 40]);
        assert_eq!(app.row, app.summary.inversions.len() - 1);
        // switching tabs starts at the top
        let app = press(app, &[KeyCode::Char('2'), KeyCode::Char('j')]);
        assert_eq!(app.row, 1);
        let app = press(app, &[KeyCode::Down; 5]);
        assert_eq!(app.row, 2);
        assert_eq!(press(app, &[KeyCode::Char('4'), KeyCode::Down]).row, 0);
    }

    #[test]
    fn enter_opens_detail_and_esc_closes_it_before_quitting() {
        let app = press(bad(), &[KeyCode::Enter]);
        assert!(app.detail);
        let app = press(app, &[KeyCode::Esc]);
        assert!(!app.detail && !app.quit);
        assert!(press(app, &[KeyCode::Esc]).quit);
        assert!(!press(bad(), &[KeyCode::Char('3'), KeyCode::Enter]).detail);
        assert!(press(bad(), &[KeyCode::Char('q')]).quit);
    }
}
