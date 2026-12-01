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

//! The Threads tab: every thread in scope with its wakeup latency.

use crate::tui::app::App;
use crate::tui::view::grid_window;
use crate::units::ns;
use ratatui::layout::Rect;
use ratatui::Frame;

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let opt = |v: Option<u32>| v.map_or("-".into(), |v| v.to_string());
    let threads = &app.summary.threads;
    let total = app.rows();
    let title = format!("Threads: {}", threads.len()) + &app.filter_note(threads.len());
    let header = [
        "pid",
        "tid",
        "name",
        "prio",
        "policy",
        "wakeup p50",
        "wakeup max",
    ];
    grid_window(frame, area, &title, &header, total, app.row, |range| {
        range
            .filter_map(|pos| app.visible_at(pos))
            .map(|k| {
                let t = &threads[k];
                vec![
                    t.pid.to_string(),
                    t.tid.to_string(),
                    t.name.clone().unwrap_or_default(),
                    opt(t.priority),
                    opt(t.policy),
                    t.wakeup.as_ref().map_or("-".into(), |w| ns(w.p50_ns)),
                    t.wakeup.as_ref().map_or("-".into(), |w| ns(w.max_ns)),
                ]
            })
            .collect()
    });
}
