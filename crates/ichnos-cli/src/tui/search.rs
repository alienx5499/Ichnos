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

//! The `/` filter: which rows of the Inversions and Threads tabs it keeps,
//! and its one-line input. `App::row` counts the kept rows.

use super::app::{App, Overlay, Pane, Tab};
use crate::units::hex;
use ichnos_core::{Inversion, Summary, ThreadPrio};
use ratatui::crossterm::event::KeyCode;
use std::collections::HashMap;

impl App {
    /// Whether the current tab has the `/` filter.
    pub fn searchable(&self) -> bool {
        matches!(self.tab, Tab::Inversions | Tab::Threads) && self.pane != Pane::Timeline
    }

    /// The summary index of each row the current tab shows, in order.
    pub fn visible(&self) -> Vec<usize> {
        let s = &self.summary;
        let needle = self.filter.to_lowercase();
        match self.tab {
            Tab::Inversions => {
                let names = names(s);
                let keep = |i: &Inversion| matches(&inversion_fields(i, &names), &needle);
                keep_where(&s.inversions, keep)
            }
            Tab::Threads => keep_where(&s.threads, |t| {
                let name = t.name.clone().unwrap_or_default();
                matches(&[name, t.tid.to_string(), t.pid.to_string()], &needle)
            }),
            Tab::Latency => (0..self.latency().len()).collect(),
            Tab::Gate => (0..self.gate.as_ref().map_or(0, Vec::len)).collect(),
        }
    }

    /// The selected inversion with its summary index.
    pub fn inversion(&self) -> Option<(usize, &Inversion)> {
        if self.tab != Tab::Inversions {
            return None;
        }
        let index = *self.visible().get(self.row)?;
        Some((index, &self.summary.inversions[index]))
    }

    /// `, filter "tid 4": 3 of 16` after a tab title, or nothing.
    pub fn filter_note(&self, total: usize) -> String {
        if self.filter.is_empty() && self.overlay != Overlay::Filter {
            return String::new();
        }
        let shown = self.visible().len();
        format!(", filter \"{}\": {shown} of {total}", self.filter)
    }

    /// Keys while the filter input is open: text edits it, Enter keeps
    /// it, Esc clears it.
    pub(super) fn search_key(mut self, code: KeyCode) -> Self {
        match code {
            KeyCode::Enter => self.overlay = Overlay::None,
            KeyCode::Esc => return self.cleared(),
            KeyCode::Backspace => {
                self.filter.pop();
            }
            KeyCode::Char(c) => self.filter.push(c),
            _ => return self,
        }
        Self { row: 0, ..self }
    }

    /// No filter, the input closed and the same row still selected: with
    /// every row shown, its summary index is its row.
    pub(super) fn cleared(self) -> Self {
        let row = self.visible().get(self.row).copied().unwrap_or(0);
        Self {
            filter: String::new(),
            overlay: Overlay::None,
            row,
            ..self
        }
    }
}

fn keep_where<T>(items: &[T], keep: impl Fn(&T) -> bool) -> Vec<usize> {
    (0..items.len()).filter(|&k| keep(&items[k])).collect()
}

/// Thread names by pid and tid; inversions carry only the ids.
fn names(s: &Summary) -> HashMap<(u32, u32), &str> {
    s.threads
        .iter()
        .filter_map(|t| Some(((t.pid, t.tid), t.name.as_deref()?)))
        .collect()
}

/// What the filter looks in: the mutex as the table shows it, and each
/// thread's tid, pid and name.
fn inversion_fields(i: &Inversion, names: &HashMap<(u32, u32), &str>) -> Vec<String> {
    let threads = [Some(i.waiter), Some(i.owner), i.chain_end, Some(i.medium)];
    let thread = |t: ThreadPrio| {
        let name = names.get(&(t.pid, t.tid)).copied().unwrap_or_default();
        [t.tid.to_string(), t.pid.to_string(), name.to_string()]
    };
    let mut fields = vec![hex(i.sync_p)];
    fields.extend(threads.into_iter().flatten().flat_map(thread));
    fields
}

/// Whether any field holds `needle` (already lower case), ignoring case.
fn matches(fields: &[String], needle: &str) -> bool {
    needle.is_empty() || fields.iter().any(|f| f.to_lowercase().contains(needle))
}

#[cfg(test)]
#[path = "search_tests.rs"]
pub(super) mod tests;
