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
mod view;

use crate::{gate, load};
use anyhow::{bail, Result};
use app::App;
use ichnos_core::{Baseline, Config, GateOptions};
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::DefaultTerminal;
use std::io::IsTerminal;
use std::path::Path;

/// The `ichnos gate` defaults, plus failing on inversions: finding them is
/// what the viewer is for.
const OPTIONS: GateOptions = GateOptions {
    max_regress: 0.2,
    fail_on_inversion: true,
};

/// `compare` builds the baseline from a second trace; `baseline` reads one.
pub fn run(
    trace: &Path,
    compare: Option<&Path>,
    baseline: Option<&Path>,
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
    let checks = base.map(|b| {
        gate::lines(&ichnos_core::gate(
            &b,
            std::slice::from_ref(&summary),
            &OPTIONS,
        ))
    });
    let app = App::new(trace.display().to_string(), summary, checks);
    // try_init also installs a panic hook that restores the terminal; a
    // failure half way (raw mode on, no alternate screen) is undone here.
    let mut terminal = ratatui::try_init().map_err(|err| {
        ratatui::restore();
        err
    })?;
    let result = event_loop(&mut terminal, app);
    ratatui::restore();
    result
}

fn event_loop(terminal: &mut DefaultTerminal, mut app: App) -> Result<()> {
    while !app.quit {
        terminal.draw(|frame| view::draw(frame, &app))?;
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
