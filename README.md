# ichnos

<img width="3198" height="1800" alt="ichnos: a tracker reads footprints in the snow while a messenger waits at a one-lane bridge" src="https://github.com/user-attachments/assets/0df8022a-fd6d-44c0-a587-9625aa97b2a1" />

ichnos reads a QNX 8.0 `tracelogger` capture on the host, names every priority inversion in it (mutex, semaphore and message passing) with the threads involved, reports control-loop latency, and fails the CI build when either gets worse.

## Results on real QNX captures

The same three-thread program on QNX 8.0.0, recorded with `tracelogger -w`, once with the bug and once with the fix. Every number below is printed by `ichnos report` on the committed fixtures, so you can check it yourself in a minute (see [Build and run](#build-and-run)).

| Trace | What ichnos names | Worst | Deadline misses | Boosts seen |
|---|---|---|---|---|
| `inversion-bad.kev` (mutex, `PTHREAD_PRIO_NONE`) | 16 priority inversions | 25.01 ms | 16 of 300 | 0 |
| `inversion-fixed.kev` (mutex, `PTHREAD_PRIO_INHERIT`) | 0 inversions | wait 1.84 ms | 0 of 300 | 40, owner 10 -> 30 |
| `inversion-sem.kev` (binary `sem_t`) | 13 semaphore stalls | 25.02 ms | 12 of 300 | none possible |
| `inversion-ipc-bad.kev` (`_NTO_CHF_FIXED_PRIORITY` channel) | 74 message-passing inversions | 25.05 ms | 72 of 299 | 0 |
| `inversion-ipc-fixed.kev` (default channel) | 0 inversions | lock wait 2.11 ms | 0 of 300 | server 10 -> 30 |

Over 20 runs of each mutex mode in one boot (min / median / max), high's worst lock wait was 25,038 / 25,054 / 25,396 us in bad mode and 1,398 / 1,716.5 / 1,931 us in fixed mode; deadline misses were 12 / 15.5 / 21 against 0 / 0 / 0. Every bad run missed deadlines and no fixed run did.

These captures come from QEMU in software emulation (TCG) on a Mac, not from real hardware. Compare bad against fixed from the same setup; do not read any number here as a hardware latency.

<img width="2700" height="900" alt="Record with tracelogger, carry the .kev to the host, ichnos reads it, names the inversion, and the gate fails the build" src="https://github.com/user-attachments/assets/f0110547-c4b2-4dcd-9c75-3b6fb083fb2d" />

## Why this matters

<img width="3198" height="1800" alt="A messenger with an orange flag waits at one end of a one-lane stone bridge while an ox cart stands at the far end, its driver bent over a lantern, under a sundial cut into the cliff" src="https://github.com/user-attachments/assets/691002db-d380-4057-b2bb-e334f84e9fa4" />

Priority inversion happens when a high-priority thread waits for a resource held by a low-priority thread, and a medium-priority thread that needs nothing from either keeps the low one off the CPU. The high thread ends up waiting on the medium one, and no single line of code looks wrong. In 1997 this kept resetting the computer of NASA's Mars Pathfinder lander on Mars: a low-priority task held a mutual exclusion semaphore that the high-priority bus distribution task needed, medium-priority tasks preempted the low one, the scheduler task found the bus cycle unfinished, and the spacecraft reset. JPL fixed it from Earth by changing the semaphore's creation flags to enable priority inheritance ([Glenn Reeves, "What really happened on Mars?"](https://www.cs.unc.edu/~anderson/teach/comp790/papers/mars_pathfinder_long_version.html)).

I built ichnos for automotive software, where a missed control-loop deadline in a driver-assistance or chassis function is a safety problem, not a slow frame, and where QNX is a common choice: BlackBerry reports that QNX technology is embedded in more than 275 million vehicles ([BlackBerry Form 10-K, fiscal 2026](https://www.sec.gov/Archives/edgar/data/1070235/000107023526000039/bbry-20260228.htm)). An inversion like the one above shows up as rare, unexplained deadline misses. QNX already records everything needed to explain them; ichnos turns the trace into a named cause and a CI check.

## Try it in your browser

The playground runs the same reader and analysis as `ichnos report`, compiled to WebAssembly. Drop a `.kev` file on the page or click one of the five fixtures above, and it shows the summary, the inversion, semaphore and message-passing tables, latency, and the inversion checks of `ichnos gate --fail-on-inversion`. It runs entirely in your browser; the trace is never uploaded.

Hosted copy: URL to be added here once I publish it.

The compiled WebAssembly and its bindings are committed in `playground/pkg`, so serving the page needs no Rust: `scripts/assemble-playground.sh` gathers the page, `pkg` and the samples into `playground/dist`. That is what `vercel.json` runs, so the repository deploys as a static site on Vercel as it is.

After changing the analysis, rebuild the WebAssembly and commit `playground/pkg` again (needs `rustup target add wasm32-unknown-unknown`; the script installs the matching `wasm-bindgen` CLI under `target/tools` on first run):

```sh
./scripts/build-playground.sh
npx --yes http-server playground/dist -p 8080
```

Then open http://localhost:8080. Any static file server works; the page needs no backend. A trace without the demo's run-start marker is analysed across all processes, as `--all` would.

## Quickstart

Needs a stable Rust toolchain; no QNX installation. The fixtures are QEMU captures of the same program with a mutex that has no priority inheritance (`inversion-bad.kev`), one that has it (`inversion-fixed.kev`), a binary semaphore in its place (`inversion-sem.kev`), and native message passing on a fixed-priority or a default channel (`inversion-ipc-bad.kev`, `inversion-ipc-fixed.kev`); see `qnx/README.md`.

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
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  1.367 s  23.46 ms
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  1.617 s  23.45 ms
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  1.827 s  23.42 ms
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  2.037 s  25.01 ms
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  2.248 s  23.47 ms
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  2.589 s  18.91 ms
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  2.877 s  25.01 ms
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  2.932 s  11.43 ms
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  3.390 s  13.13 ms
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  3.429 s  15.92 ms
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  3.640 s  17.38 ms
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  3.967 s  25.01 ms
  0x1ecbaf8af0  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  4.020 s  14.69 ms

Priority inheritance boosts: 0

Marker latency: 300 loops, 16 deadline misses
  metric        count  p50       p90       p99       max
  wake latency  300    3.57 ms   6.37 ms   16.18 ms  16.71 ms
  response      300    210.0 us  686.1 us  23.72 ms  25.28 ms
  lock wait     469    3.0 us    7.0 us    23.51 ms  25.07 ms

Worst sync waits
  kind       waits  worst     object        waiter         owner          at
  mutex      37     25.03 ms  0x1ecbaf8af0  tid 4 prio 30  tid 2 prio 10  3.967 s
  semaphore  0      -         -             -              -              -
```

The high-priority thread (tid 4, priority 30) waits on a mutex held by tid 2 (priority 10) while tid 3 (priority 20) runs. On `inversion-fixed.kev` the same report shows 0 inversions and 40 boosts of tid 2 from priority 10 to 30.

On `inversion-sem.kev` it shows 0 inversions and 13 semaphore stalls instead (worst 25.02 ms): a semaphore has no owner, so no inheritance applies, and the report names the lower thread that ran and the likely holder left Ready.

On `inversion-ipc-bad.kev`, where high sends a QNX message to a priority 10 server on a `_NTO_CHF_FIXED_PRIORITY` channel, it shows 74 message-passing inversions (worst 25.05 ms) with the channel, connection, server, client and medium; `inversion-ipc-fixed.kev` shows none and the server boosted from 10 to 30.

`--format md` prints the same report as Markdown for a PR comment, `--format json` prints every field. `ichnos inversions <trace>` prints one line per inversion in time order; message-passing inversions and semaphore stalls get an `ipc:` or `sem:` prefix (and mutex ones `mutex:` beside them). `--pid N` or `--all` choose the process (default: the one that wrote the run-start marker), and `--min-inversion 100us` hides shorter episodes.

### Record a baseline, then gate

```sh
ichnos baseline fixtures/inversion-fixed.kev -o baseline.json
ichnos gate fixtures/inversion-bad.kev --baseline baseline.json --fail-on-inversion --junit ichnos-gate.xml
```

```text
ichnos: baseline of 1 trace(s) written to baseline.json
ichnos gate: 1 candidate trace(s)
  result  check                detail
  FAIL    no_inversions        1 of 1 run(s) have priority inversions; worst 25.01 ms: waiter tid 4 prio 30 blocked on mutex 0x1ecbaf8af0 held by tid 2 prio 10 while tid 3 prio 20 ran
  pass    waits_resolved       every mutex wait judged in 1 run(s)
  FAIL    inversions           median 16 (worst 16) vs baseline median 0, limit 0
  FAIL    inversion_max_ns     median 25.01 ms (worst 25.01 ms) vs baseline median 0 ns, limit 0 ns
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

### Look closer

- `ichnos tui <trace>` browses inversions, latency, threads and gate results in the terminal, with a timeline of one lane per thread around each inversion; `--compare <trace>` gates against a second trace. See [docs/tui.md](docs/tui.md).
- `ichnos export <trace> --format chrome -o trace.json` writes every thread state, marker and inversion as Chrome trace JSON for [ui.perfetto.dev](https://ui.perfetto.dev). See [docs/perfetto.md](docs/perfetto.md).
- `ichnos mcp` serves the same analysis as Model Context Protocol tools. See [docs/mcp.md](docs/mcp.md).
- [docs/real-traces.md](docs/real-traces.md): ichnos on stock QNX captures with no demo running, checked against `traceprinter`. [docs/large-traces.md](docs/large-traces.md): time and memory on a 2 GiB trace.

## Use of QNX

The demo workload in `qnx/workload/src/` uses native QNX calls on purpose, and the host tool decodes what the QNX kernel records.

| QNX mechanism | Where | Why |
|---|---|---|
| `tracelogger -w -n 0 -s 8` | `qnx/capture/capture.sh`, `write_snippets` | Wide mode is what makes thread events carry the priority and `SYNC_MUTEX_LOCK` carry the mutex owner; without it an inversion cannot be judged. `-n 0` lifts the buffer cap so the run-end marker is always in the trace. |
| `TraceEvent` with `_NTO_TRACE_INSERTUSRSTREVENT` and `_NTO_TRACE_INSERTSUSEREVENT` | `markers.hpp`, `mark` | Run start and end, loop start and end, deadline misses and lock request/acquire/release as user events, so ichnos measures latency from the same trace. |
| `SCHED_FIFO` priorities 10, 20, 30 (main at 40) | `main.cpp`, `start_fifo_thread`, `main` | The low, medium and high threads that make the inversion possible. |
| `ThreadCtl(_NTO_TCTL_RUNMASK)` | `main.cpp`, `pin_to_cpu0` | Pins all three threads to CPU 0 so they really compete for one CPU. |
| `TimerCreate` + `TimerSettime(TIMER_ABSTIME)` with a `SIGEV_PULSE_INIT` pulse, `ChannelCreate(_NTO_CHF_PRIVATE)`, `ConnectAttach`, `MsgReceivePulse` | `qnx.hpp`, `periodic_timer_s` and `channel_s::wait_pulse`; used in `main.cpp`, `high_thread` | The 10 ms control loop is pulse-driven with an absolute first expiry, so every ideal release time is known. |
| `pthread_mutexattr_setprotocol` with `PTHREAD_PRIO_NONE` or `PTHREAD_PRIO_INHERIT` | `qnx.hpp`, `mutex_s` | QNX mutexes default to inheritance, so bad mode must turn it off on purpose; fixed mode keeps it. |
| `sem_t` (`sem_init`, `sem_wait`, `sem_post`) | `qnx.hpp`, `semaphore_s` | A semaphore has no owner, so the kernel has nobody to boost. |
| `ChannelCreate(_NTO_CHF_FIXED_PRIORITY)` or default, `ConnectAttach`, `MsgSend`, `MsgReceive`, `MsgReply`, `MsgSendPulse` | `ipc.hpp`, `ipc_server_s` | A QNX server normally runs at its client's priority; the fixed-priority channel turns that off and recreates the inversion over message passing. |
| Kernel calls `SYNC_MUTEX_LOCK`, `SYNC_SEM_WAIT` | `crates/ichnos-kev/src/kercall.rs`, `KernelCall::mutex_args` and `sem_wait_sync_p`; `crates/ichnos-core/src/sync.rs`, `SyncModel::on_kernel_call` | Mutex address and owner word, semaphore address. |
| Kernel calls `MSG_SENDV`, `MSG_RECEIVEV` | `crates/ichnos-kev/src/msg.rs`, `msg_call`; `crates/ichnos-core/src/ipc_link.rs`, `MsgLinks` | Which connection a client sent on and which server picked the message up. |
| Thread states `MUTEX`, `SEM`, `SEND`, `REPLY`, `RECEIVE` with priority | `crates/ichnos-kev/src/thread.rs`, `ThreadState`; `crates/ichnos-kev/src/decode.rs` | Who blocked, on what, for how long, and who ran meanwhile. |
| `traceprinter` from the SDP | `fixtures/*.traceprinter.txt`; `crates/ichnos-kev/tests/golden.rs`, `golden_wide.rs`, `golden_ipc.rs` | Golden tests compare the decoder event by event with QNX's own trace printer. |

The low and medium demo threads busy-wait on purpose (`spin_for_us` in `qnx.hpp`): they stand in for CPU work, and the scenario needs real CPU contention. The control loop spins only for its 200 us of work; between periods it blocks in `MsgReceivePulse` until the timer pulse arrives, with no busy-wait.

## Build and run

What I used:

- QNX SDP 8.0.0 (the traces report `TRACE_SYS_RELEASE 8.0.0`), with a free non-commercial licence.
- Target: QEMU aarch64le `virt` board (`qemu-system-aarch64 -machine virt-8.2 -cpu cortex-a710 -smp 2 -m 1G`, QEMU 11.1.3 on the host), image built with `mkqnximage --type=qemu --arch=aarch64le`.
- Target toolchain: `q++ -Vgcc_ntoaarch64le -std=c++20` (the SDP's qcc driver, GCC 12.2.0), run inside the QNX docker-mac container ([gitlab.com/qnx/projects/docker-mac](https://gitlab.com/qnx/projects/docker-mac), Ubuntu 22.04 base) on a Mac. A Linux host with the SDP installed works the same way.
- Host tool: stable Rust 1.75 or newer (I build with 1.98.0), on macOS, Linux or Windows.

### Run ichnos on the committed fixtures (no QNX needed)

```sh
cargo build --release
./target/release/ichnos report fixtures/inversion-bad.kev
./target/release/ichnos report fixtures/inversion-ipc-bad.kev
./target/release/ichnos tui fixtures/inversion-bad.kev
cargo test
```

Prebuilt binaries and other install routes: [docs/install.md](docs/install.md).

### Build the demo and record new traces

With the `qnx-build` container running (SDP at `~/qnx800`, host `$HOME` mounted at `/home/$USER`) and `qemu-system-aarch64` on the host:

```sh
qnx/capture/capture.sh             # build, boot QEMU, record all five fixtures
qnx/capture/capture.sh --runs 20   # 20 bad and 20 fixed runs, prints the spread
```

To build only the workload, inside the container: `. ~/qnx800/qnxsdp-env.sh && make -C qnx/workload`. [qnx/README.md](qnx/README.md) describes the threads, markers and capture steps; the [codelab](codelab/ichnos-priority-inversion.md) walks through SDP setup, the QEMU image, tracelogger, traceprinter, the fix and the CI gate step by step.

## How it is built

<img width="2398" height="1500" alt="ichnos-cli depends on ichnos-core, which depends on ichnos-kev; the trace comes from tracelogger on a QNX 8.0 target in QEMU" src="https://github.com/user-attachments/assets/9b3aac5d-0abd-437e-8bb3-f77452bfe839" />

`ichnos-kev` reads the `.kev` file as a stream, `ichnos-core` turns events into inversions, boosts and latency statistics without any I/O, and `ichnos-cli` handles files, output formats and exit codes.

## In CI

The repository is also a GitHub Action that runs the gate on your traces and uploads the JUnit report. See [docs/github-action.md](docs/github-action.md).
