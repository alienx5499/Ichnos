# Terminal viewer

`ichnos tui` opens one trace in the terminal: its priority inversions, marker latency, threads and, when given something to compare with, the gate result.

## Usage

```sh
ichnos tui fixtures/inversion-bad.kev
```

Gate the trace against a second trace, which becomes a one-trace baseline:

```sh
ichnos tui fixtures/inversion-bad.kev --compare fixtures/inversion-fixed.kev
```

Or against a baseline file written by `ichnos baseline`:

```sh
ichnos tui candidate.kev --baseline baseline.json
```

The gate takes the same rules as `ichnos gate`: `--max-regress` sets the allowed growth (default 20%) and `--fail-on-inversion` fails on any priority inversion (off by default):

```sh
ichnos tui fixtures/inversion-bad.kev --compare fixtures/inversion-fixed.kev --max-regress 50% --fail-on-inversion
```

`--pid`, `--all` and `--min-inversion` work as they do for `ichnos report`.

The viewer needs a terminal on stdout. With piped or redirected output it exits with code 2; use `ichnos report` there.

## Tabs

1. Inversions: one row per inversion with start, duration, mutex, and the waiter, owner and medium thread with their priorities. Enter opens a detail pane for the selected row.
2. Latency: wake latency, response and lock wait statistics from the run's markers, with a bar chart of the selected metric's percentiles.
3. Threads: every thread with its name, last priority and policy, and wakeup latency.
4. Gate: one pass or FAIL row per check, as `ichnos gate` prints them. The selected check's full message wraps below the table.

## Keys

| Key | Action |
|---|---|
| Tab, Shift-Tab, 1 to 4 | switch tab |
| j, k, Up, Down | move the selection |
| Enter | open or close the inversion detail |
| Esc | close the detail, or quit |
| q, Ctrl-C | quit |

## Building without it

The viewer is behind the default `tui` cargo feature. `cargo build -p ichnos-cli --no-default-features` builds the binary without ratatui and crossterm and without the `tui` subcommand.

Screenshot: to be added from the demo recording.
