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
mod scale;
mod timeline;
mod view;

use crate::{gate, load};
use anyhow::{bail, Context, Result};
use app::App;
use ichnos_core::{Baseline, Config, GateOptions, Lane, LaneBuilder, Summary, ThreadKey};
use ichnos_kev::SortedReader;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::DefaultTerminal;
use std::collections::HashMap;
use std::io::IsTerminal;
use std::path::Path;

/// `compare` builds the baseline from a second trace; `baseline` reads one.
/// `options` are the `ichnos gate` rules for the Gate tab.
pub fn run(
    trace: &Path,
    compare: Option<&Path>,
    baseline: Option<&Path>,
    options: &GateOptions,
    config: &Config,
) -> Result<()> {
    if !std::io::stdout().is_terminal() {
        bail!("tui needs a terminal on stdout; use `ichnos report` for piped output");
    }
    let summary = load::summarize(trace, config)?;
    let base = match (compare, baseline) {
        (Some(path), _) => Some(Baseline::new(
            format!("ichnos {}", env!("CARGO_PKG_VERSION")),
            vec![path.display().to_string()],
            &[load::summarize(path, config)?],
        )),
        (None, Some(path)) => Some(load::baseline(path)?),
        (None, None) => None,
    };
    let checks = base.map(|b| checks(&b, &summary, options));
    let app = App::new(trace.display().to_string(), summary, checks);
    // try_init also installs a panic hook that restores the terminal; a
    // failure half way (raw mode on, no alternate screen) is undone here.
    let mut terminal = ratatui::try_init().map_err(|err| {
        ratatui::restore();
        err
    })?;
    let result = event_loop(&mut terminal, trace, app);
    ratatui::restore();
    result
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
    let shown = trace.display();
    let reader = SortedReader::from_path(trace).with_context(|| format!("{shown}: cannot read"))?;
    let mut lanes = LaneBuilder::new(from, to, &keys);
    for event in reader {
        if !lanes.push(&event.with_context(|| format!("{shown}: corrupt trace"))?) {
            break;
        }
    }
    Ok(lanes.finish())
}

fn event_loop(terminal: &mut DefaultTerminal, trace: &Path, mut app: App) -> Result<()> {
    // lanes per (inversion, zoom), so stepping back is instant
    let mut cache: HashMap<(usize, i8), Vec<Lane>> = HashMap::new();
    while !app.quit {
        let open = app.timeline.then_some((app.row, app.zoom));
        if let Some(key) = open.filter(|k| !cache.contains_key(k)) {
            // the loading line shows while the read runs synchronously
            terminal.draw(|frame| view::draw(frame, &app, None))?;
            cache.insert(key, read_lanes(trace, &app)?);
        }
        let lanes = open.and_then(|k| cache.get(&k)).map(Vec::as_slice);
        terminal.draw(|frame| view::draw(frame, &app, lanes))?;
        if let Event::Key(key) = event::read()? {
            // raw mode turns Ctrl-C into a key press, so it quits here
            if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
                break;
            }
            if key.kind == KeyEventKind::Press {
                app = app.key(key.code);
            }
        }
    }
    Ok(())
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
        assert!(!default.iter().any(|l| l.name == "no_inversions"));
        assert!(!names(&default, true).is_empty());
        // --fail-on-inversion adds one failing check
        let strict = gate(0.2, true);
        let mut expected = names(&default, true);
        expected.insert(0, "no_inversions");
        assert_eq!(names(&strict, true), expected);
        // a looser --max-regress passes the metrics that grew from nonzero
        let loose = names(&gate(1e9, false), true);
        assert!(loose.len() < names(&default, true).len(), "{loose:?}");
    }
}
