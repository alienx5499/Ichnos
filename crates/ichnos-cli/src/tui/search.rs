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
use ichnos_core::{Inversion, Summary};
use ratatui::crossterm::event::KeyCode;
use std::collections::HashMap;
use std::fmt::Write as _;

impl App {
    /// Whether the current tab has the `/` filter.
    pub fn searchable(&self) -> bool {
        matches!(self.tab, Tab::Inversions | Tab::Threads) && self.pane != Pane::Timeline
    }

    /// Whether a non-empty filter is active on a searchable tab.
    pub(super) fn is_filtered(&self) -> bool {
        !self.filter.is_empty() && matches!(self.tab, Tab::Inversions | Tab::Threads)
    }

    /// Unfiltered row count of the current tab.
    pub(super) fn raw_rows(&self) -> usize {
        match self.tab {
            Tab::Inversions => self.summary.inversions.len(),
            Tab::Threads => self.summary.threads.len(),
            Tab::Latency => self.latency().len(),
            Tab::Gate => self.gate.as_ref().map_or(0, Vec::len),
        }
    }

    /// The summary index of the visible row at `pos`, in O(1).
    pub(super) fn visible_at(&self, pos: usize) -> Option<usize> {
        if self.is_filtered() {
            self.filtered.get(pos).copied()
        } else {
            (pos < self.raw_rows()).then_some(pos)
        }
    }

    /// The summary index of each row the current tab shows, in order.
    #[cfg(test)]
    pub fn visible(&self) -> Vec<usize> {
        if self.is_filtered() {
            self.filtered.clone()
        } else {
            (0..self.raw_rows()).collect()
        }
    }

    /// Recomputes `filtered` from `filter` when `filter` changes.
    fn compute_filtered(&self) -> Vec<usize> {
        let needle = self.filter.to_lowercase();
        let rows = match self.tab {
            Tab::Inversions => &self.search.inversions,
            Tab::Threads => &self.search.threads,
            Tab::Latency | Tab::Gate => return Vec::new(),
        };
        (0..rows.len())
            .filter(|&k| contains_ci(&rows[k], &needle))
            .collect()
    }

    /// The selected inversion with its summary index.
    pub fn inversion(&self) -> Option<(usize, &Inversion)> {
        if self.tab != Tab::Inversions {
            return None;
        }
        let index = self.visible_at(self.row)?;
        Some((index, &self.summary.inversions[index]))
    }

    /// `, filter "tid 4": 3 of 16` after a tab title, or nothing.
    pub fn filter_note(&self, total: usize) -> String {
        if self.filter.is_empty() && self.overlay != Overlay::Filter {
            return String::new();
        }
        let shown = self.rows();
        format!(", filter \"{}\": {shown} of {total}", self.filter)
    }

    /// Keys while the filter input is open: text edits it, Enter keeps
    /// it, Esc clears it.
    pub(super) fn search_key(self, code: KeyCode) -> Self {
        match code {
            KeyCode::Enter => Self {
                overlay: Overlay::None,
                row: 0,
                ..self
            },
            KeyCode::Esc => self.cleared(),
            KeyCode::Backspace => {
                let mut filter = self.filter;
                filter.pop();
                Self { filter, ..self }.refiltered()
            }
            KeyCode::Char(c) => {
                let mut filter = self.filter;
                filter.push(c);
                Self { filter, ..self }.refiltered()
            }
            _ => self,
        }
    }

    /// The rows matching the edited filter, from the first.
    fn refiltered(self) -> Self {
        let filtered = match self.filter.is_empty() {
            true => Vec::new(),
            false => self.compute_filtered(),
        };
        Self {
            filtered,
            row: 0,
            ..self
        }
    }

    /// No filter, the input closed and the same row still selected: with
    /// every row shown, its summary index is its row.
    pub(super) fn cleared(self) -> Self {
        let row = self.visible_at(self.row).unwrap_or(0);
        Self {
            filter: String::new(),
            filtered: Vec::new(),
            overlay: Overlay::None,
            row,
            ..self
        }
    }
}

/// Each row's searchable fields, NUL-separated so matches do not cross
/// fields. Built once: the summary does not change while the viewer runs.
#[derive(Debug, Default)]
pub(super) struct SearchText {
    inversions: Vec<String>,
    threads: Vec<String>,
}

impl SearchText {
    pub(super) fn new(s: &Summary) -> Self {
        let names = names(s);
        let inversions = s.inversions.iter().map(|i| {
            let mut out = String::with_capacity(128);
            write_inversion_fields(i, &names, &mut out);
            out
        });
        let threads = s.threads.iter().map(|t| {
            let name = t.name.as_deref().unwrap_or_default();
            format!("{name}\0{}\0{}", t.tid, t.pid)
        });
        Self {
            inversions: inversions.collect(),
            threads: threads.collect(),
        }
    }
}

/// Thread names by pid and tid; inversions carry only the ids.
fn names(s: &Summary) -> HashMap<(u32, u32), &str> {
    s.threads
        .iter()
        .filter_map(|t| Some(((t.pid, t.tid), t.name.as_deref()?)))
        .collect()
}

/// Writes an inversion's searchable fields (mutex hex, and each thread's tid,
/// pid, and name) into `out`.
fn write_inversion_fields(i: &Inversion, names: &HashMap<(u32, u32), &str>, out: &mut String) {
    let _ = write!(out, "{}", hex(i.sync_p));
    let threads = [Some(i.waiter), Some(i.owner), i.chain_end, Some(i.medium)];
    for t in threads.into_iter().flatten() {
        let name = names.get(&(t.pid, t.tid)).copied().unwrap_or_default();
        let _ = write!(out, "\0{}\0{}\0{name}", t.tid, t.pid);
    }
}

/// Whether `haystack` holds `needle` (already lower case), ignoring case.
/// Uses zero-allocation byte matching when both sides are ASCII.
fn contains_ci(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle.is_ascii() {
        let n = needle.as_bytes();
        return haystack
            .as_bytes()
            .windows(n.len())
            .any(|w| w.eq_ignore_ascii_case(n));
    }
    haystack.to_lowercase().contains(needle)
}

#[cfg(test)]
#[path = "search_tests.rs"]
pub(super) mod tests;
