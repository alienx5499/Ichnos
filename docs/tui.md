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

## Splash

At start the viewer plays the ichnos logo for about 0.9 s: a light sweeps left to right across the raised three-toed footprint and the three timeline lines draw in, the orange notch lights up last, then a shine runs across the toes. Under it the `ichnos` lettering wipes in left to right with the trace file name, and the finished logo holds for 0.4 s. The trace is read meanwhile, so the splash costs no extra time; if reading takes longer, the finished logo stays with a `reading trace...` line until the viewer is ready. On quit a 0.4 s reverse plays (the notch dims, the light retreats right to left) and the terminal is restored as before, with nothing left in the shell.

Any key or mouse click skips the start splash; any key (such as q again) or click skips the end one. The splash is off with `--no-splash`, when `ICHNOS_NO_SPLASH=1` or `CI` is set, and when the terminal is smaller than the smallest logo (70 columns by 22 rows). The largest of three logo sizes that fits with the lettering under it is drawn (152x36 from 156x48, 93x23 from 97x35, 66x16 from 70x28); a terminal too short for that gets the largest logo that fits with a plain `ichnos` line instead.

The art is pre-rendered: each frame was rendered offline as a lit 3D relief of the logo and turned into coloured glyphs (each run swaps the fill glyphs inside the footprint for random ones of the same ink, so no two starts look alike), and the frames ship in `crates/ichnos-report/src/splash/*.frames` (run-length encoded, about 90 KB for all three sizes). The logo sets only foreground colours, so it reads on light and dark terminal themes; the lettering (`splash/title.txt`) also sets background colours for its block shading.

## Tabs

1. Inversions: one row per inversion with the mutex, the owner, waiter and medium thread with their priorities, start and duration, in the columns of `ichnos report`. Enter or `t` opens the Timeline of the selected row; `d` opens a detail pane under the table. A trace map under the table plots every inversion across the whole trace (see Trace map).
2. Latency: wake latency, response and lock wait statistics from the run's markers, with a bar chart of the selected metric's percentiles.
3. Threads: every thread with its name, last priority and policy, and wakeup latency.
4. Gate: one pass or FAIL row per check, as `ichnos gate` prints them. The selected check's full message wraps below the table.

## Trace map

The strip under the inversions table spans the trace from its first event to its last, with `0 ns` at the left and the trace length at the right. Each inversion is a bar in the column where it started, as tall as its duration against the worst inversion of the trace; when several start in one column, the longest is drawn. The selected inversion is orange, the others dim. A click on the strip selects the inversion nearest to the clicked column (the left one on a tie), and the arrow keys move on from there. The strip takes six rows and is left out when the table would keep fewer than three rows.

## Filter

`/` on the Inversions or Threads tab opens a one-line filter in place of the key hints. Typing narrows the table to the rows where a thread's name, tid or pid, or (for inversions) the mutex address as the table shows it, contains the text, ignoring case. Backspace removes a character, Enter keeps the filter and gives the keys back to the table, and Esc clears it, keeping the selected row selected among all rows. While a filter is set, the table title adds it with the match count, such as `filter "abc": 3 of 16`; the selection, the detail pane and the Timeline (with Left and Right) work on the matching rows, and the trace map draws only the matching inversions. Esc in the table clears a kept filter before it quits, and switching tabs drops it.

## Timeline

The Timeline shows what each thread of one inversion did around it, one lane per thread:

- `high`: the waiter, blocked on the mutex.
- `low`: the thread it waited for: the mutex owner, or the end of the chain when the owner was itself blocked on another mutex.
- `owner`: the mutex owner, only when it was itself blocked on another mutex.
- `medium`: the thread that ran meanwhile.

Each lane's label gives the role, tid and priority at the time of the inversion, for example `high   tid 4 p30`. Across the lane, running is drawn as solid green blocks, ready (runnable but not running) as a light shade, a mutex, semaphore, condvar or rwlock wait in orange, and any other wait as dim dots. The row under each lane names the states that fit and marks a priority change, such as the owner's boost under inheritance, with `↑p30` where it happened.

The window runs from a quarter of the inversion's duration (at least 2 ms) before it to the same after it. The time axis below the lanes counts milliseconds from the window start and brackets the inversion in orange with its duration. The detail text sits above the lanes: all of it when the terminal has room, else its first three lines.

The lanes are read on demand: the viewer reopens the trace and reads it from the start up to the window end, showing a loading line meanwhile. For a late inversion in a large trace this takes a few seconds; each inversion and zoom level is read once per session and then kept.

## Keys

| Key | Action |
|---|---|
| Tab, Shift-Tab, 1 to 4 | switch tab |
| j, k, Up, Down | move the selection |
| PageUp, PageDown | move the selection by the rows on screen |
| Home, End | select the first or last row |
| Enter, t | open the Timeline of the selected inversion |
| d | open or close the inversion detail |
| Left, Right | previous or next inversion (in the Timeline) |
| +, - | zoom the Timeline window in or out by a factor of two |
| ? | open or close the key help |
| / | filter the Inversions or Threads rows; Enter keeps the filter, Esc clears it |
| Esc | close the help, the Timeline or the detail, clear the filter, or quit |
| q, Ctrl-C | quit |

`?` lists these keys in a popup over the screen. While it is open the other keys do nothing; `?` or Esc closes it and q still quits.

## Mouse

| Action | Effect |
|---|---|
| wheel | move the selection in a table; zoom the Timeline (up zooms in) |
| click a tab title | switch to that tab |
| click the trace map | select the nearest inversion |

The viewer turns on mouse reporting at start and off at exit, also after a panic. If the terminal refuses it, the viewer runs on keys alone. With mouse reporting on, most terminals select text with Shift held down.

## Layout

The screen follows the terminal size. A table longer than its area scrolls with the selection and shows a scrollbar on its right border. The inversion detail and the gate message are as tall as their text wrapped at the current width, but at most half of the tab, so the table keeps room. The inversions table is as tall as its rows, with the trace map right under its last row; when the rows overflow, the table takes all the room above the map and scrolls. The map hides when the table would keep fewer than three rows. In the Timeline the lanes grow with the height, up to eight rows each, with the spare rows between them; on a short terminal the detail text above them drops to three lines. Below 60 columns by 15 rows the viewer shows `terminal too small: need 60x15` until the terminal is resized.

## Building without it

The viewer is behind the default `tui` cargo feature. `cargo build -p ichnos-cli --no-default-features` builds the binary without ratatui and crossterm and without the `tui` subcommand.

Screenshot: to be added from the demo recording.
