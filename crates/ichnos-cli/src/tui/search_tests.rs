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

//! The `/` filter on fixtures/inversion-bad.kev, with a few inversions
//! moved to another mutex and thread so the filter has something to split.

use super::*;
use crate::tui::app::tests::bad;
use ichnos_core::ThreadSummary;

/// Inversions 2, 5 and 9 are on mutex 0xabc123; 9's medium is tid 77,
/// a thread named `Logger`.
pub fn mixed() -> App {
    let App {
        title,
        mut summary,
        gate,
        ..
    } = bad();
    for k in [2, 5, 9] {
        summary.inversions[k].sync_p = 0xabc123;
    }
    summary.inversions[9].medium.tid = 77;
    let pid = summary.inversions[9].medium.pid;
    summary.threads.push(ThreadSummary {
        pid,
        tid: 77,
        name: Some("Logger".into()),
        priority: None,
        policy: None,
        wakeup: None,
    });
    // `new` builds the search text from the summary
    App::new(title, summary, gate)
}

pub fn typed(app: App, text: &str) -> App {
    let app = app.key(KeyCode::Char('/'));
    text.chars().fold(app, |app, c| app.key(KeyCode::Char(c)))
}

#[test]
fn filter_narrows_rows_and_counts_them() {
    let app = typed(mixed(), "ABC1");
    assert!(app.overlay == Overlay::Filter);
    assert_eq!(app.visible(), [2, 5, 9]);
    assert_eq!(app.filter_note(16), ", filter \"ABC1\": 3 of 16");
    // a thread name, any case, and a tid
    assert_eq!(typed(mixed(), "logg").visible(), [9]);
    assert_eq!(typed(mixed(), "77").visible(), [9]);
    // the pid matches every row; nothing matches an unknown word
    assert_eq!(typed(mixed(), "569362").rows(), 16);
    assert_eq!(typed(mixed(), "nothing").rows(), 0);
    // Backspace widens it again
    let app = typed(mixed(), "logx").key(KeyCode::Backspace);
    assert_eq!(app.filter, "log");
    assert_eq!(app.visible(), [9]);
    assert_eq!(bad().filter_note(16), "");
}

#[test]
fn typing_takes_the_keys_until_enter_and_esc_clears() {
    // q, digits and ? are text while the input is open
    let app = typed(mixed(), "q?2");
    assert!(!app.quit && app.overlay != Overlay::Help && app.tab == Tab::Inversions);
    assert_eq!(app.filter, "q?2");
    // Enter keeps the filter and gives the keys back
    let app = typed(mixed(), "abc").key(KeyCode::Enter);
    assert!(app.overlay != Overlay::Filter && app.filter == "abc");
    let app = app.key(KeyCode::Down).key(KeyCode::Down);
    assert_eq!(app.row, 2);
    assert_eq!(app.key(KeyCode::Down).row, 2, "stays on the last match");
    // Esc while typing clears it
    let app = typed(mixed(), "abc").key(KeyCode::Esc);
    assert!(app.overlay != Overlay::Filter && app.filter.is_empty() && !app.quit);
    assert_eq!(app.rows(), 16);
    // Esc after Enter clears it before quitting
    let app = typed(mixed(), "abc").key(KeyCode::Enter).key(KeyCode::Esc);
    assert!(app.filter.is_empty() && !app.quit);
    assert!(app.key(KeyCode::Esc).quit);
}

#[test]
fn selection_maps_to_the_real_inversion() {
    let app = typed(mixed(), "abc").key(KeyCode::Enter);
    let app = app.key(KeyCode::Down);
    let (index, inv) = app.inversion().unwrap();
    assert_eq!(index, 5);
    assert_eq!(inv.start_ns, app.summary.inversions[5].start_ns);
    let start = inv.start_ns;
    // the Timeline and its window follow the filtered row
    let app = app.key(KeyCode::Char('t'));
    let (from, to) = app.window().unwrap();
    assert!(from < start && start < to);
    let app = app.key(KeyCode::Right);
    assert_eq!(app.inversion().unwrap().0, 9);
    assert_eq!(app.key(KeyCode::Right).inversion().unwrap().0, 9);
}

#[test]
fn slash_opens_only_on_inversions_and_threads() {
    assert!(bad().key(KeyCode::Char('/')).overlay == Overlay::Filter);
    let threads = typed(bad().key(KeyCode::Char('3')), "zzz");
    assert_eq!(
        (threads.overlay == Overlay::Filter, threads.rows()),
        (true, 0)
    );
    assert!(
        bad()
            .key(KeyCode::Char('2'))
            .key(KeyCode::Char('/'))
            .overlay
            != Overlay::Filter
    );
    assert!(
        bad()
            .key(KeyCode::Char('4'))
            .key(KeyCode::Char('/'))
            .overlay
            != Overlay::Filter
    );
    assert!(
        bad()
            .key(KeyCode::Char('t'))
            .key(KeyCode::Char('/'))
            .overlay
            != Overlay::Filter
    );
    // a tab switch drops the filter
    let app = typed(mixed(), "abc").key(KeyCode::Enter).key(KeyCode::Tab);
    assert!(app.filter.is_empty());
}

#[test]
fn clearing_the_filter_keeps_the_selected_inversion() {
    // the second match is inversion 5; Esc in the table clears and stays on it
    let kept = typed(mixed(), "abc").key(KeyCode::Enter).key(KeyCode::Down);
    let app = kept.key(KeyCode::Esc);
    assert!(app.filter.is_empty() && !app.quit);
    assert_eq!((app.row, app.inversion().unwrap().0), (5, 5));
    // Esc in the reopened input does the same
    let kept = typed(mixed(), "abc").key(KeyCode::Enter).key(KeyCode::End);
    let app = kept.key(KeyCode::Char('/')).key(KeyCode::Esc);
    assert!(app.filter.is_empty() && app.overlay != Overlay::Filter);
    assert_eq!(app.row, 9);
    // with nothing matching there is no selection to keep
    assert_eq!(typed(mixed(), "zzz").key(KeyCode::Esc).row, 0);
}
