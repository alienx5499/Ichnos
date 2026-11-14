# ichnos

![ichnos: a tracker reads footprints in the snow while a messenger waits at a one-lane bridge](docs/img/hero.webp)

Trace analyser for QNX 8.0: reads `tracelogger` captures, measures per-thread wakeup latency and jitter, finds priority inversions, and gates CI on worst-case latency.

Work in progress.

![Record with tracelogger, carry the .kev to the host, ichnos reads it, names the inversion, and the gate fails the build](docs/img/how-it-works.webp)

## Quickstart

Needs a stable Rust toolchain; no QNX installation. The fixtures are QEMU captures of the same program with a mutex that has no priority inheritance (`inversion-bad.kev`), one that has it (`inversion-fixed.kev`), and a binary semaphore in its place (`inversion-sem.kev`); see `qnx/README.md`.

```sh
cargo install --path crates/ichnos-cli
```

### Report on one trace

```sh
ichnos report fixtures/inversion-bad.kev
```

```text
ichnos report: fixtures/inversion-bad.kev
  trace: QNX 8.0.0 QEMU_virt, 2 CPU(s), 21628 events over 6.001 s
  process: pid 569362 (data/ichnos-demo)
  run: ichnos-demo mode=bad period_us=10000 deadline_us=5000

Priority inversions: 16, worst 25.01 ms, total 316.39 ms
  mutex         owner          waiter         medium (ran)   start    duration
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  1.079 s  20.42 ms
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  1.249 s  15.26 ms
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  1.329 s  20.42 ms
  (13 more rows)

Priority inheritance boosts: 0

Marker latency: 300 loops, 16 deadline misses
  metric        count  p50       p90       p99       max
  wake latency  300    3.57 ms   6.37 ms   16.18 ms  16.71 ms
  response      300    210.0 us  686.1 us  23.72 ms  25.28 ms
  lock wait     469    3.0 us    7.0 us    23.51 ms  25.07 ms

Worst sync waits
  kind       waits  worst     object        waiter         holder         at
  mutex      37     25.03 ms  0x1ecbaf8af0  tid 4 prio 30  tid 2 prio 10  3.967 s
  semaphore  0      -         -             -              -              -
```

The high-priority thread (tid 4, priority 30) waits on a mutex held by tid 2 (priority 10) while tid 3 (priority 20) runs. On `inversion-fixed.kev` the same report shows 0 inversions and 40 boosts of tid 2 from priority 10 to 30.

On `inversion-sem.kev` it shows 0 inversions and 13 semaphore stalls instead (worst 25.02 ms): a semaphore has no owner, so no inheritance applies, and the report names the lower thread that ran and the likely holder left Ready.

On `inversion-ipc-bad.kev`, where high sends a QNX message to a priority 10 server on a `_NTO_CHF_FIXED_PRIORITY` channel, it shows 74 message-passing inversions (worst 25.05 ms) with the channel, connection, server, client and medium; `inversion-ipc-fixed.kev` shows none and the server boosted from 10 to 30.

`--format md` prints the same report as Markdown for a PR comment, `--format json` prints every field. `ichnos inversions <trace>` prints one line per inversion. `--pid N` or `--all` choose the process (default: the one that wrote the run-start marker), and `--min-inversion 100us` hides shorter episodes.

### Record a baseline, then gate

```sh
ichnos baseline fixtures/inversion-fixed.kev -o baseline.json
ichnos gate fixtures/inversion-bad.kev --baseline baseline.json --fail-on-inversion --junit ichnos-gate.xml
```

```text
ichnos gate: 1 candidate trace(s)
  result  check                detail
  FAIL    no_inversions        1 of 1 run(s) have priority inversions; worst 25.01 ms: waiter tid 4 prio 30 blocked on mutex 0x1ecbaf8af0 held by tid 2 prio 10 while tid 3 prio 20 ran
  pass    waits_resolved       every mutex wait judged in 1 run(s)
  FAIL    inversions           median 16 (worst 16) vs baseline median 0, limit 0
  FAIL    worst_inversion_ns   median 25.01 ms (worst 25.01 ms) vs baseline median 0 ns, limit 0 ns
  FAIL    deadline_misses      median 16 (worst 16) vs baseline median 0, limit 0
  FAIL    response_p99_ns      median 23.72 ms (worst 23.72 ms) vs baseline median 1.58 ms, limit 1.90 ms
  FAIL    response_max_ns      median 25.28 ms (worst 25.28 ms) vs baseline median 2.08 ms, limit 2.50 ms
  FAIL    wake_latency_p99_ns  median 16.18 ms (worst 16.18 ms) vs baseline median 6.81 ms, limit 8.17 ms
  FAIL    lock_wait_max_ns     median 25.07 ms (worst 25.07 ms) vs baseline median 1.87 ms, limit 2.25 ms
  FAIL    mutex_wait_max_ns    median 25.03 ms (worst 25.03 ms) vs baseline median 1.84 ms, limit 2.21 ms
gate: FAIL, 9 of 10 checks failed
```

Exit code 1. Gating `inversion-fixed.kev` against the same baseline passes every check (exit 0).

- Exit codes: 0 pass, 1 regression or inversion, 2 usage error or unreadable/corrupt trace.
- Each metric's median over the candidate traces must stay within `--max-regress` (default 20%) of the baseline median. Pass several traces to `baseline` and `gate` to smooth run-to-run noise; the baseline keeps median and worst per metric.
- `--junit` writes one testcase per check. With `GITHUB_ACTIONS=true` each failed check is also printed as a `::error` annotation.

The fixture timings come from QEMU software emulation, so compare bad against fixed from the same setup; they are not hardware latencies.

### Look closer

- `ichnos tui <trace>` browses inversions, latency, threads and gate results in the terminal; `--compare <trace>` gates against a second trace. See [docs/tui.md](docs/tui.md).
- `ichnos export <trace> --format chrome -o trace.json` writes every thread state, marker and inversion as Chrome trace JSON for [ui.perfetto.dev](https://ui.perfetto.dev). See [docs/perfetto.md](docs/perfetto.md).

## How it is built

![ichnos-cli depends on ichnos-core, which depends on ichnos-kev; the trace comes from tracelogger on a QNX 8.0 target in QEMU](docs/img/architecture.webp)

`ichnos-kev` reads the `.kev` file as a stream, `ichnos-core` turns events into inversions, boosts and latency statistics without any I/O, and `ichnos-cli` handles files, output formats and exit codes.

## In CI

The repository is also a GitHub Action that runs the gate on your traces and uploads the JUnit report. See [docs/github-action.md](docs/github-action.md).

## Learn it step by step

[codelab/ichnos-priority-inversion.md](codelab/ichnos-priority-inversion.md) walks through building the demo on QNX 8.0 in QEMU, recording traces with tracelogger, finding the inversion with traceprinter and ichnos, fixing it, and gating it in CI.

## Recording your own traces

[qnx/README.md](qnx/README.md) describes the demo workload, its trace markers and the capture script.
