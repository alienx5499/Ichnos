# Viewing a trace in Perfetto

`ichnos export` writes a `.kev` trace as Chrome trace JSON, which Perfetto UI and `chrome://tracing` open as they are.

```sh
ichnos export fixtures/inversion-bad.kev --format chrome -o bad.json
```

The export reads the trace once and writes events as it goes, so memory stays flat on large traces. The inversion slices come from the same analysis as `ichnos inversions` and take the same `--pid`, `--all` and `--min-inversion` options. A trace without a run-start marker still exports, with a warning and no inversion slices; pass `--all` or `--pid` to get them.

## Open it

1. Go to [ui.perfetto.dev](https://ui.perfetto.dev).
2. Click **Open trace file** and pick `bad.json`, or drop the file on the page.

Nothing is uploaded: Perfetto UI parses the file in the browser.

## What the tracks mean

- **One process per QNX pid**, named from the trace when the trace names it.
- **One track per thread**, named `<name> (tid N) prio P`, or `tid N prio P` when the trace has no name. `P` is the last priority the trace showed for the thread.
- **Slices on a thread track** are its states: `RUNNING`, `READY`, and blocked states such as `MUTEX`, `CONDVAR`, `SEM`, `RECEIVE` or `NANOSLEEP`. Each slice lasts until the thread's next state event. Its args hold the `cpu` and the `priority` at the time. States still open at the end of the trace end at the last event.
- **Instant markers** are the program's `TraceEvent()` user events, on the thread that was running on their CPU: `run start`, `run summary`, `loop start`, `loop end`, `deadline miss`, `lock request`, `lock acquired` and `lock released` (see the marker table in `qnx/README.md`). Other codes show as `user event N`. Args hold the payload (`d0`/`d1`, `text` or `words`).
- **ichnos: inversions** is a separate process with one slice per priority inversion, named `priority inversion`. Its args hold the waiter, owner and medium thread (pid, tid, priority), the mutex address in hex, the medium thread's CPU and the duration in microseconds.

Times are microseconds from the first event in the trace.

To see an inversion, click a `priority inversion` slice, note its time, then look at the waiter's track (in `MUTEX`), the medium thread's track (`RUNNING`) and the owner's track (`READY`) over the same span.
