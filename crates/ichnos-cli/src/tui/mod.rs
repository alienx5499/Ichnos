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

//! `ichnos tui`: one trace in a terminal viewer, optionally gated.

mod app;
mod help;
mod input;
mod layout;
mod logo;
mod scale;
mod search;
mod splash;
mod tabs;
mod timeline;
mod title;
mod trace_map;
mod view;

use crate::{gate, load};
use anyhow::{anyhow, bail, Result};
use app::App;
use ichnos_core::{Baseline, Config, GateOptions, Lane, LaneBuilder, Summary, ThreadKey};
use ratatui::crossterm::event::{self, DisableMouseCapture, EnableMouseCapture};
use ratatui::crossterm::ExecutableCommand;
use ratatui::layout::Rect;
use ratatui::DefaultTerminal;
use std::collections::HashMap;
use std::io::IsTerminal;
use std::path::Path;

/// `compare` builds the baseline from a second trace; `baseline` reads one.
/// `options` are the `ichnos gate` rules for the Gate tab. `no_splash`
/// skips the logo at start and exit.
pub fn run(
    trace: &Path,
    compare: Option<&Path>,
    baseline: Option<&Path>,
    options: &GateOptions,
    config: &Config,
    no_splash: bool,
) -> Result<()> {
    if !std::io::stdout().is_terminal() {
        bail!("tui needs a terminal on stdout; use `ichnos report` for piped output");
    }
    let art = splash::art(no_splash);
    // try_init also installs a panic hook that restores the terminal; a
    // failure half way (raw mode on, no alternate screen) is undone here.
    let mut terminal = ratatui::try_init().map_err(|err| {
        ratatui::restore();
        err
    })?;
    let mouse = capture_mouse();
    let name = trace.file_name().map_or_else(
        || trace.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    // the trace loads while the splash plays
    let result = std::thread::scope(|scope| {
        let job = scope.spawn(|| new_app(trace, compare, baseline, options, config));
        if let Some(art) = &art {
            splash::intro(&mut terminal, art, &name, || job.is_finished())?;
        }
        let app = job
            .join()
            .map_err(|_| anyhow!("reading the trace panicked"))??;
        event_loop(&mut terminal, trace, app)?;
        match &art {
            Some(art) => splash::outro(&mut terminal, art, &name),
            None => Ok(()),
        }
    });
    if mouse {
        release_mouse();
    }
    ratatui::restore();
    result
}

fn new_app(
    trace: &Path,
    compare: Option<&Path>,
    baseline: Option<&Path>,
    options: &GateOptions,
    config: &Config,
) -> Result<App> {
    let summary = load::summarize(trace, config)?;
    let base = match (compare, baseline) {
        (Some(path), _) => Some(load::new_baseline(
            &[path],
            &[load::summarize(path, config)?],
        )),
        (None, Some(path)) => Some(load::baseline(path)?),
        (None, None) => None,
    };
    let checks = base.map(|b| checks(&b, &summary, options));
    Ok(App::new(trace.display().to_string(), summary, checks))
}

/// The Gate tab's rows: the one viewed trace gated against `base`.
fn checks(base: &Baseline, summary: &Summary, options: &GateOptions) -> Vec<gate::Line> {
    gate::lines(&ichnos_core::gate(
        base,
        std::slice::from_ref(summary),
        options,
    ))
}

/// The lanes of the selected inversion's timeline, read on demand: the
/// trace is streamed from its start up to the window end, so a late
/// inversion in a big trace takes a while.
fn read_lanes(trace: &Path, app: &App) -> Result<Vec<Lane>> {
    let Some((from, to)) = app.window() else {
        return Ok(Vec::new());
    };
    let keys: Vec<ThreadKey> = app
        .lane_threads()
        .iter()
        .map(|(_, t)| ThreadKey {
            pid: t.pid,
            tid: t.tid,
        })
        .collect();
    let (_, events) = load::events(trace)?;
    let mut lanes = LaneBuilder::new(from, to, &keys);
    for event in events {
        if !lanes.push(&event?) {
            break;
        }
    }
    Ok(lanes.finish())
}

fn event_loop(terminal: &mut DefaultTerminal, trace: &Path, mut app: App) -> Result<()> {
    // lanes per (inversion, zoom), so stepping back is instant
    let mut cache: HashMap<(usize, i8), Vec<Lane>> = HashMap::new();
    while !app.quit {
        let open = app
            .inversion()
            .filter(|_| app.pane == app::Pane::Timeline)
            .map(|(i, _)| (i, app.zoom));
        if let Some(key) = open.filter(|k| !cache.contains_key(k)) {
            // the loading line shows while the read runs synchronously
            terminal.draw(|frame| view::draw(frame, &app, None))?;
            cache.insert(key, read_lanes(trace, &app)?);
        }
        let lanes = open.and_then(|k| cache.get(&k)).map(Vec::as_slice);
        terminal.draw(|frame| view::draw(frame, &app, lanes))?;
        let event = event::read()?;
        let size = terminal.size()?;
        app = input::apply(app, &event, Rect::new(0, 0, size.width, size.height));
    }
    Ok(())
}

/// Turns on mouse reports; without them the viewer still runs on keys.
/// The panic hook turns them off before ratatui's restores the terminal.
fn capture_mouse() -> bool {
    if std::io::stdout().execute(EnableMouseCapture).is_err() {
        return false;
    }
    let restore = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        release_mouse();
        restore(info);
    }));
    true
}

fn release_mouse() {
    // nothing more to undo if the terminal is gone
    let _ = std::io::stdout().execute(DisableMouseCapture);
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// `summary` gated against a baseline of fixtures/inversion-fixed.kev.
    pub fn gated(summary: &Summary, options: &GateOptions) -> Vec<gate::Line> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/inversion-fixed.kev"
        );
        let fixed = load::summarize(path.as_ref(), &Default::default()).unwrap();
        checks(
            &Baseline::new("test".into(), vec![], &[fixed]),
            summary,
            options,
        )
    }

    fn names(lines: &[gate::Line], failed: bool) -> Vec<&'static str> {
        let pick = |l: &&gate::Line| l.failed() == failed;
        lines.iter().filter(pick).map(|l| l.name).collect()
    }

    #[test]
    fn gate_tab_follows_the_flags() {
        let bad = app::tests::bad().summary;
        let gate = |max_regress, fail_on_inversion| {
            let options = GateOptions {
                max_regress,
                fail_on_inversion,
            };
            gated(&bad, &options)
        };
        // the `ichnos gate` defaults: no inversion check
        let default = gate(0.2, false);
        assert!(!default.iter().any(|l| l.name == ichnos_core::NO_INVERSIONS));
        assert!(!names(&default, true).is_empty());
        // --fail-on-inversion adds one failing check
        let strict = gate(0.2, true);
        let mut expected = names(&default, true);
        expected.insert(0, ichnos_core::NO_INVERSIONS);
        assert_eq!(names(&strict, true), expected);
        // a looser --max-regress passes the metrics that grew from nonzero
        let loose = names(&gate(1e9, false), true);
        assert!(loose.len() < names(&default, true).len(), "{loose:?}");
    }
}
