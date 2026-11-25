# Viewing a trace in Perfetto

`ichnos export` writes a `.kev` trace as Chrome trace JSON, which Perfetto UI and `chrome://tracing` open as they are.

```sh
ichnos export fixtures/inversion-bad.kev --format chrome -o bad.json
```

The export reads the trace once and writes events as it goes, so memory stays flat on large traces. The finding slices (mutex inversions, message-passing inversions and semaphore stalls) come from the same analysis as `ichnos inversions`, one slice per line it lists, and take the same `--pid`, `--all` and `--min-inversion` options. A trace without a run-start marker still exports, with a warning and no finding slices; pass `--all` or `--pid` to get them.

## Open it

1. Go to [ui.perfetto.dev](https://ui.perfetto.dev).
2. Click **Open trace file** and pick `bad.json`, or drop the file on the page.

Nothing is uploaded: Perfetto UI parses the file in the browser.

## What the tracks mean

- **One process per QNX pid**, named from the trace when the trace names it.
- **One track per thread**, named `<name> (tid N) prio P`, or `tid N prio P` when the trace has no name. `P` is the last priority the trace showed for the thread.
- **Slices on a thread track** are its states: `RUNNING`, `READY`, and blocked states such as `MUTEX`, `CONDVAR`, `SEM`, `RECEIVE` or `NANOSLEEP`. Each slice lasts until the thread's next state event. Its args hold the `cpu` and the `priority` at the time. States still open at the end of the trace end at the last event.
- **Instant markers** are the program's `TraceEvent()` user events, on the thread that was running on their CPU: `run start`, `run summary`, `loop start`, `loop end`, `deadline miss`, `lock request`, `lock acquired` and `lock released` (see the marker table in `qnx/README.md`). Other codes show as `user event N`. Args hold the payload (`d0`/`d1`, `text` or `words`).
- **ichnos: inversions** is a separate process with one slice per mutex priority inversion, named `priority inversion`. Its args hold the waiter, the mutex `owner` and the medium thread (pid, tid, priority), the `chain_end` thread (the end of the chain of mutex waits when the owner was itself blocked on a mutex, else `null`), the `mutex` address in hex, the `cpu` the medium thread ran on and `duration_us`. This track is always present, empty when there are none.
- **ichnos: message passing** is a sibling process with one slice per message-passing inversion, named `message-passing inversion`. Its args hold the client, server and medium thread (pid, tid, priority), the channel id `chid`, the connection id `coid` in hex (both `null` when the trace does not say), the medium thread's `cpu` and `duration_us`.
- **ichnos: semaphores** is a sibling process with one slice per semaphore stall, named `semaphore stall`. Its args hold the `waiter`, the lower thread that ran (`medium`), the `likely_holder` (`null` unless exactly one candidate was seen), the `semaphore` address in hex (`null` when the trace lacks the wait call), the `cpu` the `medium` thread used and `duration_us`.

Each kind has its own track so slices of different kinds never overlap on one row and each track can be pinned or hidden on its own. The message-passing and semaphore tracks appear only when the trace has such findings.

Times are microseconds from the first event in the trace.

To see an inversion, click a `priority inversion` slice, note its time, then look at the waiter's track (in `MUTEX`), the medium thread's track (`RUNNING`) and the owner's track (`READY`) over the same span. For a `message-passing inversion`, the client sits in `REPLY` or `SEND` while the medium runs and the server waits `READY`; for a `semaphore stall`, the waiter sits in `SEM` while the `medium` thread runs.
