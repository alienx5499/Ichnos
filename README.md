<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.png">
    <img src="docs/images/logo-light.png" alt="ichnos logo: a three-toed footprint pressed across three timeline lines, with an orange notch on the middle line" width="300">
  </picture>
</p>

<h1 align="center">ichnos</h1>

<p align="center"><b>Finds the priority inversion in your QNX trace, and fails the build when it creeps back.</b></p>

<p align="center"><a href="https://github.com/alienx5499/Ichnos/actions/workflows/ci.yml"><img src="https://github.com/alienx5499/Ichnos/actions/workflows/ci.yml/badge.svg" alt="CI"></a> <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-1e2a33?style=flat-square" alt="Apache 2.0 license"></a></p>

<img width="3465" height="1950" alt="ichnos: a tracker reads footprints in the snow while a messenger waits at a one-lane bridge" src="docs/images/hero.png" />

**ichnos reads a QNX 8.0 `tracelogger` capture on the host, names every priority inversion in it (mutex, semaphore and message passing) with the threads involved, reports control-loop latency, and fails the CI build when either gets worse.**

Tested on 877 real QNX 8.0 captures in QEMU: 770 demo runs (462 of 462 broken caught, 0 false alarms in 308 fixed) plus 107 stock QNX traces under network, disk and CPU load (0 flagged). Testing on stock software found and fixed 3 real bugs in ichnos.

Built for the QNX Global Hackathon 2026.

![QNX SDP](https://img.shields.io/badge/QNX_SDP-8.0.0-1e2a33?style=flat-square) ![Rust](https://img.shields.io/badge/Rust-1.88%2B-1e2a33?style=flat-square&logo=rust&logoColor=white) ![C++](https://img.shields.io/badge/C%2B%2B-20-1e2a33?style=flat-square) ![WebAssembly](https://img.shields.io/badge/WebAssembly-playground-1e2a33?style=flat-square&logo=webassembly&logoColor=white)

<p align="center"><img src="docs/images/built-with.png" alt="Built with QNX, Rust, WebAssembly, Perfetto and GitHub Actions" width="860"></p>

- **Live playground:** https://ichnos.0xprabal.com
- **Codelab:** https://ichnos.0xprabal.com/codelab/ (intermediate, 12 steps, about 87 min; steps 5 to 9 need no QNX install)
- **Blog:** https://www.0xprabal.com/blogs/ichnos-finding-priority-inversions-in-qnx-traces
- **Video:** https://youtu.be/jRoj8En-2Fs

https://github.com/user-attachments/assets/2826b623-727f-4c41-9c31-8c580e79a229

The playground runs in your browser; nothing is uploaded. The `ichnos` command runs on macOS, Linux or Windows and needs no QNX installation.

| At a glance   |                                                                                                                                                      |
| ------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| Built for     | QNX SDP 8.0.0 on a QEMU aarch64le `virt` target; the demo is built with QNX recursive make and the SDP's aarch64le `qcc` (GCC 12.2.0) ([build and run on QNX](#build-and-run-on-qnx)) |
| Finds         | Mutex priority inversions, semaphore stalls and message-passing inversions, each with the waiter, the owner and the medium thread that ran ([what it does](#what-it-does)) |
| Proof         | 5 real QNX 8.0.0 captures in `fixtures/`; every number in [Measured](#measured-on-real-captures) is printed by `ichnos report` on them               |
| Bad vs fixed  | 16 inversions and 16 of 300 deadline misses without priority inheritance; 0 and 0 with it ([measured](#measured-on-real-captures))                 |
| Decoder check | Golden tests compare the decoder event by event with QNX's own `traceprinter` ([check it yourself](#check-the-decoder-yourself))                     |
| Scale         | A 2 GiB, 61.6 million event trace in about 6.7 s (6.64 to 6.68 s over 5 runs) with 10.7 MB peak memory for `report` ([measured](#measured-speed)) |
| Gate          | `ichnos gate` exits 1 on a regression or inversion and writes JUnit; the repository is also a [GitHub Action](docs/github-action.md) ([the CI gate](#the-ci-gate)) |
| Tests         | 323 Rust tests and 12 playground tests, all passing; two fuzz targets for the reader and the analysis ([tests](#tests))                              |

## For judges: 5-minute path

Video: [0:49](https://youtu.be/jRoj8En-2Fs?t=49) the inversion in the terminal viewer · [1:05](https://youtu.be/jRoj8En-2Fs?t=65) the same bug through message passing · [1:19](https://youtu.be/jRoj8En-2Fs?t=79) bad against fixed · [2:10](https://youtu.be/jRoj8En-2Fs?t=130) the gate fails the build · [2:24](https://youtu.be/jRoj8En-2Fs?t=144) Perfetto and the playground.

The playground needs nothing installed. It runs the same reader and analysis as `ichnos report`, compiled to WebAssembly.

1. Open https://ichnos.0xprabal.com.
2. Under "Or try a real QNX capture", click `inversion-bad.kev` (mutex, no inheritance). The verdict says the gate fails, the cards show 16 priority inversions and 16 of 300 deadline misses, and the table lists every inversion with its mutex, owner, waiter, medium thread, start and duration.

   <p align="center"><img width="720" alt="The ichnos playground on inversion-bad.kev: the inversion gate fails, 16 priority inversions, 16 of 300 deadline misses, and the table of every inversion with mutex, owner, waiter, medium, start and duration" src="docs/images/playground.png" /></p>

   The playground on `inversion-bad.kev` (screenshot taken 18 Nov 2026).
3. Click `inversion-fixed.kev` (mutex, `PTHREAD_PRIO_INHERIT`). The same program now shows 0 inversions and 40 priority inheritance boosts, and the gate passes.
4. Click `inversion-sem.kev` (binary semaphore). It shows 13 semaphore stalls: a semaphore has no owner, so inheritance cannot help.
5. Click `inversion-ipc-bad.kev` (fixed-priority channel), then `inversion-ipc-fixed.kev` (default channel): 74 message-passing inversions, then none.
6. Read the gate rows under the report. They are the inversion checks of `ichnos gate --fail-on-inversion`, one row per check, with each failure spelled out.
7. Press "Download every field as JSON" to get the full summary, the same fields `ichnos report --format json` prints.
8. To try your own capture, drop a `.kev` file recorded with `tracelogger -w` on the page.

For the full walk-through, open the [codelab](https://ichnos.0xprabal.com/codelab/). Steps 5 to 9 use the committed fixtures, so they work without QNX: step 6 runs ichnos on the bad trace, step 7 fixes it with priority inheritance, step 8 repeats it through message passing and step 9 adds the CI gate.

Or run it locally. You need a stable Rust toolchain:

```sh
git clone https://github.com/alienx5499/Ichnos && cd Ichnos
cargo install --locked --path crates/ichnos-cli
ichnos report fixtures/inversion-bad.kev
ichnos baseline fixtures/inversion-fixed.kev -o baseline.json
ichnos gate fixtures/inversion-bad.kev --baseline baseline.json --fail-on-inversion
```

The gate prints `gate: FAIL, 9 of 10 checks failed` and exits 1 (full output in [The CI gate](#the-ci-gate)). To build the demo for QNX 8.0 and record your own traces in QEMU, see [Build and run on QNX](#build-and-run-on-qnx).

## Prize categories

- **Developer Tooling & Host Tools:** ichnos is a host tool for macOS, Linux and Windows that reads traces recorded on QNX 8.0 and gates QNX software in CI. It ships as a CLI ([install](docs/install.md)), a terminal viewer ([docs/tui.md](docs/tui.md)), a browser playground, a [GitHub Action](docs/github-action.md) and an [MCP server](docs/mcp.md).
- **Best Codelab / Tutorial:** [Find a priority inversion on QNX with tracelogger and ichnos](https://ichnos.0xprabal.com/codelab/) takes a reader from SDP setup and a QEMU image through `tracelogger`, `traceprinter`, the fix and the CI gate. It is intermediate level, 12 timed steps, about 87 minutes, and steps 5 to 9 need no QNX install (source in [`codelab/ichnos-priority-inversion.md`](codelab/ichnos-priority-inversion.md)). None of the 20 codelabs in [qnx/codelabs](https://github.com/qnx/codelabs) covers tracing yet (checked 1 Dec 2026).
- **Best use of QNX-specific Technologies:** the rules name native message passing, startup and boot customization, and real-time services among QNX-specific technologies. The demo uses all three on purpose (pulses, channels, runmask, mutex protocols, fixed-priority channels, and an image that starts `tracelogger` at boot), and the host tool decodes the QNX kernel's own trace events. The table below gives the file for each.

## QNX technologies and where they are used

<table>
<tr><th width="230">Technology</th><th>How ichnos uses it</th><th>Where</th></tr>
<tr><td width="230"><code>tracelogger -w</code></td><td>Records every fixture at boot. Wide mode is what makes thread events carry the priority and <code>SYNC_MUTEX_LOCK</code> carry the mutex owner; without it an inversion cannot be judged. The bad, fixed and semaphore fixtures were recorded with <code>tracelogger -w -s 6</code> and the two message-passing fixtures with <code>tracelogger -w -n 0 -s 8</code>; each <code>fixtures/*.traceprinter.txt</code> header shows the exact command. <code>capture.sh</code> now uses <code>-w -n 0 -s 8</code> for all five: <code>-n 0</code> lifts the buffer cap so the run-end marker is always in the trace.</td><td><a href="qnx/capture/capture.sh"><code>capture.sh</code></a>, <code>write_snippets</code></td></tr>
<tr><td width="230">The <code>.kev</code> format and kernel calls</td><td>ichnos reads <code>.kev</code> files itself, as a stream, one cursor per CPU merged by timestamp. It decodes <code>SYNC_MUTEX_LOCK</code> (mutex address and owner word) and <code>SYNC_SEM_WAIT</code> (semaphore address), and <code>MSG_SENDV</code> and <code>MSG_RECEIVEV</code> (which connection a client sent on and which server picked the message up).</td><td><a href="crates/ichnos-kev/src/sync.rs"><code>ichnos-kev/src/sync.rs</code></a>, <code>KernelCall::sync_call</code><br><a href="crates/ichnos-kev/src/msg.rs"><code>msg.rs</code></a>, <code>msg_call</code><br><a href="crates/ichnos-core/src/sync.rs"><code>ichnos-core/src/sync.rs</code></a>, <code>SyncModel::on_kernel_call</code><br><a href="crates/ichnos-core/src/ipc_link.rs"><code>ipc_link.rs</code></a>, <code>MsgLinks</code></td></tr>
<tr><td width="230">Thread states with priority</td><td><code>MUTEX</code>, <code>SEM</code>, <code>SEND</code>, <code>REPLY</code> and <code>RECEIVE</code> with the priority at each change: who blocked, on what, for how long, and who ran meanwhile.</td><td><a href="crates/ichnos-kev/src/thread.rs"><code>thread.rs</code></a>, <code>ThreadState</code><br><a href="crates/ichnos-kev/src/decode.rs"><code>decode.rs</code></a></td></tr>
<tr><td width="230"><code>TraceEvent</code> user events</td><td><code>_NTO_TRACE_INSERTUSRSTREVENT</code> and <code>_NTO_TRACE_INSERTSUSEREVENT</code> mark run start and end, loop start and end, deadline misses and lock request, acquire and release, so ichnos measures latency from the same trace.</td><td><a href="qnx/workload/src/markers.hpp"><code>markers.hpp</code></a>, <code>mark</code></td></tr>
<tr><td width="230"><code>traceprinter</code></td><td>The SDP's own trace printer. Golden tests compare the decoder with it event by event, and the capture script checks every new trace with it.</td><td><a href="fixtures"><code>fixtures/*.traceprinter.txt</code></a><br><a href="crates/ichnos-kev/tests/golden.rs"><code>golden.rs</code></a>, <a href="crates/ichnos-kev/tests/golden_wide.rs"><code>golden_wide.rs</code></a>, <a href="crates/ichnos-kev/tests/golden_ipc.rs"><code>golden_ipc.rs</code></a></td></tr>
<tr><td width="230">Priority inheritance (<code>PTHREAD_PRIO_INHERIT</code>)</td><td><code>pthread_mutexattr_setprotocol</code> with <code>PTHREAD_PRIO_NONE</code> or <code>PTHREAD_PRIO_INHERIT</code>. QNX mutexes default to inheritance, so bad mode must turn it off on purpose; fixed mode keeps it. ichnos reports each boost it sees.</td><td><a href="qnx/workload/src/qnx.hpp"><code>qnx.hpp</code></a>, <code>mutex_s</code><br><a href="qnx/workload/src/main.cpp"><code>main.cpp</code></a></td></tr>
<tr><td width="230">Message passing with <code>_NTO_CHF_FIXED_PRIORITY</code></td><td><code>ChannelCreate(_NTO_CHF_FIXED_PRIORITY)</code> or a default channel, with <code>ConnectAttach</code>, <code>MsgSend</code>, <code>MsgReceive</code>, <code>MsgReply</code> and <code>MsgSendPulse</code>. A QNX server normally runs at its client's priority; the fixed-priority channel turns that off and recreates the inversion over message passing.</td><td><a href="qnx/workload/src/ipc.hpp"><code>ipc.hpp</code></a>, <code>ipc_server_s</code></td></tr>
<tr><td width="230">Semaphores</td><td><code>sem_init</code>, <code>sem_wait</code> and <code>sem_post</code> on a binary <code>sem_t</code>. A semaphore has no owner, so the kernel has nobody to boost.</td><td><a href="qnx/workload/src/qnx.hpp"><code>qnx.hpp</code></a>, <code>semaphore_s</code></td></tr>
<tr><td width="230"><code>SCHED_FIFO</code> and <code>ThreadCtl(_NTO_TCTL_RUNMASK)</code></td><td>The low, medium and high threads at priorities 10, 20 and 30 (main at 40), all pinned to CPU 0 so they really compete for one CPU.</td><td><a href="qnx/workload/src/qnx.hpp"><code>qnx.hpp</code></a>, <code>start_fifo_thread</code> and <code>pin_to_cpu0</code>; called from <a href="qnx/workload/src/main.cpp"><code>main.cpp</code></a></td></tr>
<tr><td width="230">Timer pulses</td><td><code>TimerCreate</code> and <code>TimerSettime(TIMER_ABSTIME)</code> with a <code>SIGEV_PULSE_INIT</code> pulse, <code>ChannelCreate(_NTO_CHF_PRIVATE)</code>, <code>ConnectAttach</code> and <code>MsgReceivePulse</code>. The 10 ms control loop is pulse driven with an absolute first expiry, so every ideal release time is known.</td><td><a href="qnx/workload/src/qnx.hpp"><code>qnx.hpp</code></a>, <code>periodic_timer_s</code> and <code>channel_s::wait_pulse</code>; used in <a href="qnx/workload/src/main.cpp"><code>main.cpp</code></a>, <code>high_thread</code></td></tr>
<tr><td width="230">QEMU images and boot customization with <code>mkqnximage</code></td><td><code>mkqnximage --type=qemu --arch=aarch64le</code> builds the target image. A <code>data_files.custom</code> snippet copies the demo to <code>/data</code>, and a <code>post_start.custom</code> snippet makes the image start <code>tracelogger</code> around each demo mode at boot and print each trace to the serial console.</td><td><a href="qnx/capture/capture.sh"><code>capture.sh</code></a>, <code>write_snippets</code></td></tr>
<tr><td width="230">QNX SDP 8.0</td><td>QNX recursive make (<code>common.mk</code> with <code>PINFO</code>, an <code>ichnos-demo.use</code> usage file and <code>nto/aarch64/le</code>) builds the demo with <code>qcc -Vgcc_ntoaarch64 -EL -std=c++20</code>. Every fixture reports <code>TRACE_SYS_RELEASE 8.0.0</code>.</td><td><a href="qnx/workload/common.mk"><code>qnx/workload/common.mk</code></a></td></tr>
</table>

The low and medium demo threads busy-wait on purpose (`spin_for_us` in `qnx.hpp`): they stand in for CPU work, and the scenario needs real CPU contention. The control loop spins only for its 200 us of work. Between periods it blocks in `MsgReceivePulse` until the timer pulse arrives.

### What I used

QNX SDP 8.0.0 (the traces report `TRACE_SYS_RELEASE 8.0.0`), a QEMU aarch64le `virt` target and the SDP's aarch64le `qcc` toolchain (GCC 12.2.0). The versions and every build step are in [Build and run on QNX](#build-and-run-on-qnx). The host tool needs stable Rust 1.88 or newer (I last built and tested it with 1.100.0) on macOS, Linux or Windows.

### What is tested and what is not

| Area | Status |
| --- | --- |
| QNX SDP 8.0.0 | Tested: every committed trace reports `TRACE_SYS_RELEASE 8.0.0` |
| QNX SDP 8.0.5 | Not tested. It adds PMU and IPI trace events; the reader keeps any event kind it does not know as raw words, and the analysis skips it |
| Target | QEMU aarch64le `virt`, 2 and 4 CPUs, software emulation (TCG). Real hardware not tested |
| Capture mode | Wide mode (`tracelogger -w`) is needed to judge waits. A normal-mode trace still reads, but the gate fails (see below) |
| Captures | One committed capture per case (mutex without and with inheritance, semaphore, message passing on a fixed-priority and a default channel), plus 770 repeat captures: 77 of each case on 2 and on 4 CPUs ([results](#measured-770-repeat-captures)), and 107 captures of stock QNX under load with no demo ([results](#measured-stock-qnx-under-heavy-load)) |

### When ichnos refuses to judge

When the trace is not enough, ichnos says so instead of guessing:

- **Normal-mode trace.** Mutex waits carry no owner or priority, so ichnos cannot rule an inversion out. With `--fail-on-inversion`, `ichnos gate` fails `waits_resolved` and says what to do. On the stock normal-mode capture, `ichnos gate fixtures/boot.kev --all --baseline baseline.json --fail-on-inversion` reports `29 mutex wait(s) with no thread priorities in the trace; record with tracelogger -w so waits carry the mutex, owner and priorities`.
- **Kernel-internal mutex waits** (`MUON_MUTEX`, entered inside calls such as `MsgReceive`). No capture mode records their address or owner, so ichnos counts them as mutex waits and leaves them out of the verdict instead of failing every trace that has one.
- **Waits no capture mode can settle.** A lock call that read no owner because the owner was releasing the mutex, a wait the kernel entered with no lock call, a wait begun before the trace, or an owner the trace never shows. ichnos counts each by cause and names them in the gate's `waits_resolved` line, without failing it ([results](#measured-stock-qnx-under-heavy-load)).
- **Semaphores.** A semaphore has no owner, so ichnos reports a stall and the likely holder, not a proven one.

## The problem

<img width="3465" height="1950" alt="A messenger with an orange flag waits at one end of a one-lane stone bridge while an ox cart stands at the far end, its driver bent over a lantern, under a sundial cut into the cliff" src="docs/images/problem.png" />

Priority inversion happens when a high-priority thread waits for a resource held by a low-priority thread, and a medium-priority thread that needs nothing from either keeps the low one off the CPU. The high thread ends up waiting on the medium one, and no single line of code looks wrong.

In 1997 this kept resetting the computer of NASA's Mars Pathfinder lander on Mars. A low-priority task held a mutual exclusion semaphore that the high-priority bus distribution task needed, medium-priority tasks preempted the low one, the scheduler task found the bus cycle unfinished, and the spacecraft reset. JPL fixed it from Earth by changing the semaphore's creation flags to enable priority inheritance. In his account, Glenn Reeves also wrote: "We did see the problem before landing." ([source](https://www.cs.unc.edu/~anderson/teach/comp790/papers/mars_pathfinder_long_version.html))

I built ichnos for automotive software, where QNX is a common choice: BlackBerry reports that QNX technology is embedded in more than 275 million vehicles ([BlackBerry Form 10-K, fiscal 2026](https://www.sec.gov/Archives/edgar/data/1070235/000107023526000039/bbry-20260228.htm)). In QNX's own survey of 1,000 robotics developers, 95% said determinism is essential ([Inside the Robot](https://qnx.software/en/blog/2026/inside-the-robot)). In its 21 Oct 2026 survey of 1,100 automotive software developers, 44% named debugging and testing their biggest challenge, up 8 points in a year ([QNX](https://qnx.software/en/press-release/2026/qnx-research-finds-automotive-developers-spend-more-than-a-third-of-their-time-on-software-plumbing)). In a driver-assistance or chassis function, a missed control-loop deadline is a safety problem, not a slow frame, and an inversion like the one above shows up as rare, unexplained deadline misses.

QNX already records everything needed to explain them. Turning that trace into an answer is still left to you:

- QNX's guide to detecting priority inversion in System Profiler walks you through the timeline, search and event log, and says "you must find which higher-priority threads were prevented from running" ([QNX docs](https://qnx.com/developers/docs/8.0/com.qnx.doc.ide.userguide/topic/detecting_priority_inversion.html)).
- Until November 2026, QNX's known issues for the VS Code toolkit said that opening `.kev` files of 1.4 GB or more may crash VS Code (Ref# 3001424, [archived page](http://web.archive.org/web/20260511051825/https://www.qnx.com/developers/docs/8.0/com.qnx.doc.qnxtoolkit.user_guide/topic/qnxtoolkit_known_issues.html)). The live page, updated 16 November 2026, no longer lists it.
- The trace probe in the QNX port of Perfetto ignores priority inheritance events ([qnx-ports/perfetto](https://github.com/qnx-ports/perfetto/blob/qnx-main/docs/data-sources/qnx-probe/qnx-probe-KIL.md)), and Eclipse Trace Compass cannot read `.kev`; a QNX developer asked for a KEV to CTF converter on its mailing list in 2022 ([tracecompass-dev](https://www.eclipse.org/lists/tracecompass-dev/msg01702.html)).
- Linux has `rtla timerlat`, which stops when latency crosses a threshold and prints the blocking thread ([kernel docs](https://docs.kernel.org/tools/rtla/rtla-timerlat-top.html)).

ichnos brings that stop-and-name step to QNX `.kev` traces: it names the waiter, the holder and the thread that ran for every inversion, and adds a CI gate that fails the build when one appears.

Another hackathon tool, [qnx-blueprint](https://github.com/DmitriyTopka/qnx-blueprint), also reads `.kev` files. It checks a trace against a message-passing design you write in YAML (who may send to whom, reply budgets, isolation) and turns that design into a QNX security policy; its priority inversion check is experimental and covers message passing. ichnos needs no written design: it looks for inversions on mutexes, semaphores and message passing, with the owner chain and any priority-inheritance boosts, measures control-loop latency and deadline misses, and gates a new trace against a baseline.

## What it does

<img width="4769" height="1590" alt="Record with tracelogger, carry the .kev to the host, ichnos reads it, names the inversion, and the gate fails the build" src="docs/images/how-it-works.png" />

1. You record your program on a QNX 8.0 target with `tracelogger -w`.
2. You carry the `.kev` file to any host and run `ichnos report` on it. ichnos rebuilds every thread's state over time and names each priority inversion through a mutex, a semaphore or QNX message passing, with the waiter, the holder, the medium thread that ran, and the duration. It also lists priority inheritance boosts and the control-loop latency from markers the program writes into the same trace.
3. `ichnos baseline` records known-good traces. `ichnos gate` fails the build (exit 1, JUnit, GitHub annotations) when a new trace has an inversion or regresses past the baseline median.
4. To see why, open the trace in the terminal viewer, in the playground, or in Perfetto.

### One control loop, one sentence

<img width="3024" height="1898" alt="ichnos tui on inversion-bad.kev: the high thread (tid 4, priority 30) waits 20.42 ms on a mutex held by the low thread (tid 2, priority 10) while the medium thread (tid 3, priority 20) runs" src="docs/images/tui-bad.png" />

This is `ichnos tui fixtures/inversion-bad.kev`, one lane per thread around the first of 16 inversions. The high-priority thread (tid 4, priority 30) runs a 10 ms control loop with a 5 ms deadline. Here it waits 20.42 ms on a mutex held by tid 2 (priority 10). It waits that long because of tid 3 (priority 20), which needs nothing from either thread and keeps the owner off the CPU.

ichnos says the same thing in one sentence in the gate and in CI annotations:

```text
waiter tid 4 prio 30 blocked on mutex 0x1ecbaf8af0 held by tid 2 prio 10 while tid 3 prio 20 ran
```

When the owner was itself blocked on another mutex, the sentence follows the chain to the thread at its end, for example `held by tid 2 prio 10, itself waiting on tid 6 prio 5, while ...`.

The rule is plain code in [`crates/ichnos-core/src/inversion.rs`](crates/ichnos-core/src/inversion.rs). A wait is an inversion while the owner is Ready, every CPU the owner has run on is taken by a thread above its priority, and a third thread with a priority strictly between owner and waiter is running. Message passing works the same way with the server in place of the owner. A semaphore has no owner, so for a semaphore ichnos reports a stall, naming the lower thread that ran and the likely holder left Ready.

`ichnos inversions <trace>` prints one line per inversion in time order. Message-passing inversions and semaphore stalls get an `ipc:` or `sem:` prefix, and mutex ones `mutex:` beside them. `--pid N` or `--all` choose the process (default: the one that wrote the run-start marker), and `--min-inversion 100us` hides shorter episodes. `ichnos report --format md` prints the report as Markdown for a PR comment, and `--format json` prints every field.

### Measured: on real captures

The same three-thread program on QNX 8.0.0, recorded with `tracelogger -w`, once with the bug and once with the fix. Every number below is printed by `ichnos report` on the committed fixtures, so you can check it yourself in a minute.

| Trace                                                       | What ichnos names             | Worst             | Deadline misses | Boosts seen        |
| ----------------------------------------------------------- | ----------------------------- | ----------------- | --------------- | ------------------ |
| `inversion-bad.kev` (mutex, `PTHREAD_PRIO_NONE`)            | 16 priority inversions        | 25.01 ms          | 16 of 300       | 0                  |
| `inversion-fixed.kev` (mutex, `PTHREAD_PRIO_INHERIT`)       | 0 inversions                  | wait 1.84 ms      | 0 of 300        | 40, owner 10 -> 30 |
| `inversion-sem.kev` (binary `sem_t`)                        | 13 semaphore stalls           | 25.02 ms          | 12 of 300       | none possible      |
| `inversion-ipc-bad.kev` (`_NTO_CHF_FIXED_PRIORITY` channel) | 74 message-passing inversions | 25.05 ms          | 72 of 299       | 0                  |
| `inversion-ipc-fixed.kev` (default channel)                 | 0 inversions                  | lock wait 2.11 ms | 0 of 300        | server 10 -> 30    |

Over 20 runs of each mutex mode in one boot (min / median / max), high's worst lock wait was 25,038 / 25,054 / 25,396 us in bad mode and 1,398 / 1,716.5 / 1,931 us in fixed mode. Deadline misses were 12 / 15.5 / 21 against 0 / 0 / 0. Every bad run missed deadlines and no fixed run did.

These captures come from QEMU in software emulation (TCG) on a Mac, not from real hardware. Compare bad against fixed from the same setup, and do not read any number here as a hardware latency.

<details>
<summary>Full <code>ichnos report</code> output on <code>inversion-bad.kev</code></summary>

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

</details>

On the message-passing traces the report also names the channel and connection of each inversion.

[docs/real-traces.md](docs/real-traces.md) runs ichnos on two stock QNX captures with no demo running and checks its findings against `traceprinter`.

### Measured: 770 repeat captures

To check that ichnos is right every time and not only on the committed fixtures, I recorded the program 770 more times on QEMU: 77 runs of each of the five cases on 2 CPUs and again on 4 CPUs, three QEMU instances in parallel. `qnx/capture/matrix.sh` records them and `kev-score` grades them.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/repeat-captures-dark.png">
    <img width="900" alt="Strip chart of 770 QEMU captures: broken runs (mutex without inheritance, fixed-priority message passing, semaphore) all wait about 25 to 27 ms for the lock, fixed runs about 2 ms; ichnos caught 462 of 462 broken runs and raised 0 false alarms in 308 fixed runs" src="docs/images/repeat-captures-light.png">
  </picture>
</p>

| Case | Runs (2 + 4 CPUs) | ichnos | Median worst lock wait, 2 / 4 CPUs |
| --- | --- | --- | --- |
| Mutex, `PTHREAD_PRIO_NONE` | 154 | 154 caught | 25.08 / 25.06 ms |
| Mutex, `PTHREAD_PRIO_INHERIT` | 154 | 0 false alarms | 1.90 / 1.69 ms |
| Message passing, fixed-priority channel | 154 | 154 caught | 27.23 / 27.21 ms |
| Message passing, default channel | 154 | 0 false alarms | 2.11 / 2.11 ms |
| Binary semaphore | 154 | 154 caught | 25.05 / 25.05 ms |

ichnos caught all 462 broken runs and raised no alarm on any of the 308 fixed runs. With zero misses in 462 and zero false alarms in 308, the miss rate is below 0.65% and the false-alarm rate below 0.98% at 95% confidence (the rule of three). The lock waits are the program's own measurement, not ichnos's, so the two agree independently. The three QEMU instances shared one laptop, so treat the waits as a comparison between cases and not as latencies.

### Measured: stock QNX under heavy load

A clean result on my own demo says nothing about false alarms on software I did not write. So I also recorded 107 traces of stock QNX 8.0 with no program of mine in the image, each 8 seconds of `tracelogger -w` while the image's own tools ran a load for about 5 seconds:

| Load | What runs | Runs (2 + 4 CPUs) | Median events per trace | ichnos findings | Median worst mutex wait, 2 / 4 CPUs |
| --- | --- | --- | --- | --- | --- |
| Network | `iperf3` over loopback and `ping -f`, through `io-sock` | 26 | 0.67 million | 0 | 2.60 / 0.65 ms |
| Disk | `head`, `cp`, `tar`, `sync` and `find`, through `devb-virtio` | 27 | 0.91 million | 0 | 24.3 / 30.4 ms |
| CPU | four `gzip`, `sort` and `sha1sum` loops | 27 | 1.03 million | 0 | 8.39 / 6.53 ms |
| Mixed | all three, the `iperf3` client at priority 30 | 27 | 0.82 million | 0 | 469.6 / 31.9 ms |

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/stock-captures-dark.png">
    <img width="900" alt="Strip chart of 107 QEMU traces of stock QNX 8.0 under load, 92 million events, one dot per trace at the longest mutex wait ichnos measured, on 2 and 4 CPUs: network 26 traces, disk 27, CPU 27 and mixed 27, with medians from about 0.65 ms (network, 4 CPUs) to about 470 ms (mixed, 2 CPUs); 0 of 107 traces flagged, with 0 inversions, 0 message-passing inversions and 0 semaphore stalls" src="docs/images/stock-captures-light.png">
  </picture>
</p>

On 107 traces of stock QNX under load, 92 million events in all, ichnos reported no priority inversion, no message-passing inversion and no semaphore stall. With no false alarm in 107 runs, the false-alarm rate on this kind of load is below 2.81% at 95% confidence (the rule of three). The worst waits above are ichnos's own measurement of the longest mutex wait in each trace; none of them was an inversion.

That zero came only after fixes. The first pass over the same traces reported three false alarms, all on the mixed load at 4 CPUs, and I checked each against `traceprinter`:

- A mutex inversion with `procnto` tid 31 at priority 30 waiting on an owner at priority 0. The lock call's owner word was `0x2013_0001`. ichnos read only the tid and looked it up in the waiter's own process, which made the owner `procnto`'s idle thread. Bits 16 to 27 of the word are the low 12 bits of the owner's pid, and `0x013` matched the `iperf3` client (pid `0x36a013`), which ran at priority 30. Fixed: ichnos now takes the owner's process from those bits when they name another live process.
- Two message-passing inversions of 8 and 20 us. The `iperf3` client at priority 30 sent to the `random` server while that server sat Ready at priority 10, and an `io-sock` thread at 21 ran meanwhile. The kernel had raised the server at the send, but the trace logs a thread's priority only at its next state event, and the server's next run showed priority 30. The wait was the time to get a CPU, not missing inheritance. Fixed: a server whose every run during the wait is at the client's priority or above is no longer an inversion.

A third fix came from the worst waits. Three mixed traces showed a mutex wait of 1.6 to 2.0 s "still open at end": `timeout` had killed the process while its thread sat in a kernel mutex, and the kernel logged `PROCDESTROY` with no `THDEAD` for the thread. ichnos now ends every wait of a destroyed process. All three fixes have regression tests. They change nothing on the committed fixtures, and the 770 repeat captures above still score 462 of 462 caught with no false alarm.

The gate needed a fix too. At first `ichnos gate --fail-on-inversion` failed `waits_resolved` on all 107 traces and told me to record with `tracelogger -w`, which I had. Each trace had 4 to 377 mutex waits ichnos could not judge, and none of them lacked anything `-w` would add. ichnos now sorts such waits by cause and fails the gate only when the trace has no thread priorities, the one cause a new capture fixes. Over the 107 traces the causes were:

| Cause | Waits | Why ichnos cannot judge it |
| --- | --- | --- |
| Owner releasing | 8,946 | the lock call read owner word 0: the owner was releasing the mutex at that moment |
| No lock call for a running waiter | 1,912 | a running thread blocked with no lock call logged on its CPU; in the case I checked, a condvar signal on another CPU was logged before the waiter's own state |
| Moved by the kernel | 287 | a thread that was not running was put on the mutex with no lock call of its own (condvar broadcasts, rwlocks) |
| Begun before the trace | 1 | the thread was already blocked when the trace started |
| No thread priorities | 0 | a normal-mode trace; the gate fails and says to record with `tracelogger -w` |

The gate prints each count with its reason, so these waits stay visible; they are counted as waits, as the kernel-internal ones already were. With that, `ichnos gate --fail-on-inversion` passes all its inversion checks, `waits_resolved` included, on all 107 traces. Against a baseline of all the runs of the same load and CPU count, 39 of the 107 still fail the separate `mutex_wait_max_ns` check, because a mutex wait on QEMU varies a lot from run to run; that check compares wait times, not inversions. Two traces, both on the mixed load at 2 CPUs, still end with a thread in a kernel-internal mutex wait (`MUON_MUTEX`) that is open at the end of the trace; its process has a create event but no name and no destroy event. These waits are not in the `unresolved_mutex_waits` count, which covers only waits with no thread priorities and is 0 on all 107.

These are QEMU captures in software emulation (TCG), not hardware timings, and up to seven QEMU instances ran in parallel on one laptop, so read the waits as a comparison between loads only. Emulation also makes scheduling noisier than real hardware, which is a harder test for false alarms, and ichnos still flagged none. Some boots ran past the script's timeout; I decoded their complete traces from the console logs the same way the script does, which is why some loads have 13 runs on a CPU count and others 14. `qnx/capture/matrix.sh` with `CASES="stock-net stock-disk stock-cpu stock-mixed"` records them and `kev-score` grades them; codelab step 4 has the commands.

### Measured: speed

ichnos reads a `.kev` file as a stream, one cursor per CPU merged by timestamp, with no whole-trace buffering. I checked that on a 2 GiB trace. It is synthetic: `fixtures/inversion-bad.kev` repeated 2849 times with timestamps shifted, because pulling a real 2 GB capture off a QEMU target over its serial console is impractical.

| Trace                              | Command      | Wall time                     | Peak RSS | Inversions       |
| ---------------------------------- | ------------ | ----------------------------- | -------- | ---------------- |
| 2 GiB synthetic, 61,618,172 events | `report`     | about 6.7 s (6.64 to 6.68 s, 5 runs) | 10.7 MB  | 45584 in summary |
|                                    | `inversions` | 7.11 to 7.16 s (2 runs)       | 21.7 MB  | 45584            |
|                                    | `gate`       | 7.12 to 7.13 s (2 runs)       | 10.6 MB  | 45584 (FAIL)     |
| Real 757 KB fixture, 21628 events  | `report`     | under 0.01 s                  | 4.9 MB   | 16 in summary    |

Throughput was steady at 9.2 to 9.3 million events per second (322 to 323 MB/s) on one thread of an Apple M5 Max, with the file in the page cache and nothing else running. [bench/RESULTS.md](bench/RESULTS.md) has that run, the scaling from 256 MiB to 2 GiB, and a load-everything baseline for memory. The file grew about 2800 times, and peak RSS grew from about 4.9 MB to 10.6 MB. That growth is the list of findings (45584 = 2849 x 16 inversions), not the event stream. Four commits to the analysis halved these times without changing any output: measured side by side on the same 2 GiB trace, `report` went from 14.99 to 15.56 s down to 7.10 to 7.19 s. [docs/large-traces.md](docs/large-traces.md) has the generator, the exact commands and machine, every run, the before and after builds, and what this does and does not prove.

### The terminal viewer

`ichnos tui <trace>` browses inversions, latency, threads and gate results in the terminal. Its Timeline draws one lane per thread around each inversion, and a trace map under the table plots every inversion across the whole trace. `--compare <trace>` gates against a second trace, and `--baseline` against a baseline file. Keys, mouse and layout are in [docs/tui.md](docs/tui.md).

### The playground

https://ichnos.0xprabal.com (screenshot in the [judges' path](#for-judges-5-minute-path)) runs the same reader and analysis as `ichnos report`, compiled to WebAssembly, in a Web Worker. Drop a `.kev` file on the page or click one of the five fixtures. It shows the summary, the inversion, semaphore and message-passing tables, latency, and the inversion checks of `ichnos gate --fail-on-inversion`. It runs entirely in your browser, and the trace is never uploaded. A trace without the demo's run-start marker is analysed across all processes, as `--all` would.

### The Perfetto export

`ichnos export <trace> --format chrome -o trace.json` writes every thread state, marker and inversion as Chrome trace JSON for [ui.perfetto.dev](https://ui.perfetto.dev). Each kind of finding gets its own track. See [docs/perfetto.md](docs/perfetto.md).

<img width="2880" height="1102" alt="inversion-bad.kev exported by ichnos and opened in ui.perfetto.dev: a 20.42 ms priority inversion slice above tid 4 stuck in MUTEX while tid 3 keeps RUNNING and tid 2 sits READY" src="docs/images/perfetto-bad.png" />

## The CI gate

Record a baseline from a known-good trace, then gate new captures against it:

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

`--junit` writes one testcase per check, so CI shows each check as a test:

```xml
<testsuite name="ichnos gate" tests="10" failures="9" skipped="0">
  <testcase classname="ichnos.gate" name="no_inversions">
    <failure message="1 of 1 run(s) have priority inversions; worst 25.01 ms: waiter tid 4 prio 30 blocked on mutex 0x1ecbaf8af0 held by tid 2 prio 10 while tid 3 prio 20 ran"/>
  </testcase>
  <testcase classname="ichnos.gate" name="waits_resolved">
    <system-out>every mutex wait judged in 1 run(s)</system-out>
  </testcase>
```

<p align="center"><img width="600" alt="ichnos timeline of a 20.42 ms inversion above the gate for the fixed trace, which passes with 0 inversions" src="codelab/img/timeline-bad-vs-fixed.png" /></p>

- Exit codes: 0 pass, 1 regression or inversion, 2 usage error or unreadable or corrupt trace.
- Each metric's median over the candidate traces must stay within `--max-regress` (default 20%) of the baseline median. Pass several traces to `baseline` and `gate` to smooth run-to-run noise; the baseline keeps median and worst per metric.
- With `GITHUB_ACTIONS=true`, each failed check is also printed as a `::error` annotation.

### As a GitHub Action

The repository is also a GitHub Action. It builds ichnos, runs the gate on your traces, uploads the JUnit report and writes the gate output to the job summary. It runs on Linux and macOS runners and needs no QNX installation:

```yaml
- uses: alienx5499/Ichnos@main
  with:
    traces: traces/candidate-*.kev
    baseline: baseline.json
    max-regress: 20%
```

Inputs, outputs and exit codes: [docs/github-action.md](docs/github-action.md).

## Use ichnos from any AI client

`ichnos mcp` serves the analysis as [Model Context Protocol](https://modelcontextprotocol.io) tools on stdin and stdout, so an AI assistant can open a QNX trace, list the inversions, explain one and run the gate. The assistant explains, and ichnos supplies every number. The server only reads the files it is given and writes nothing to disk.

It works with any MCP client that starts a stdio server: command `ichnos`, args `["mcp"]`. Most clients take a config like this:

```json
{
  "mcpServers": {
    "ichnos": {
      "command": "ichnos",
      "args": ["mcp"]
    }
  }
}
```

| Tool                | What it returns                                                                                                                                                    |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `summarize_trace`   | The ichnos summary as JSON and the text report `ichnos report` prints.                                                                                             |
| `list_inversions`   | One entry per inversion with start, duration, mutex, waiter, owner, chain end, medium, CPU and one sentence written by ichnos; message-passing inversions and semaphore stalls follow. |
| `explain_inversion` | The facts for one inversion, whether a priority inheritance boost of the holder was recorded during it, the standard remedies with the trace's own numbers filled in, and what a trace cannot tell. |
| `gate`              | Pass, fail or skip per check, with the same messages as `ichnos gate`, and the overall result.                                                                     |

The four tools and their input schemas are defined in [`crates/ichnos-cli/src/mcp/schema.rs`](crates/ichnos-cli/src/mcp/schema.rs). The server speaks JSON-RPC 2.0 over stdio and accepts protocol versions 2025-06-18, 2025-03-26 and 2024-11-05. Its `initialize` reply tells the client: "Every number about a trace comes from these tools. Quote them; do not estimate or invent timings, threads or priorities."

Ask "Does `fixtures/inversion-bad.kev` have priority inversions?" and the assistant calls `list_inversions` and answers with the count (16) and the sentences ichnos wrote. Ask which line of code held the mutex, and the right answer is that the trace does not say. Arguments, scopes and an example conversation: [docs/mcp.md](docs/mcp.md).

### A real session

On 1 December 2026 I gave Claude Code (`claude -p`) this prompt with only the ichnos server registered:

> Find the priority inversions in fixtures/inversion-bad.kev, explain the worst one, and tell me whether the fixed build in fixtures/inversion-fixed.kev removes it. Quote only numbers the ichnos tools return.

It made four tool calls, in this order:

1. `list_inversions` on `fixtures/inversion-bad.kev`
2. `list_inversions` on `fixtures/inversion-fixed.kev`
3. `explain_inversion` on `fixtures/inversion-bad.kev`, index 14
4. `summarize_trace` on `fixtures/inversion-fixed.kev`

Its conclusion: "So the fixed build removes the inversion: the lock holder is raised to the waiter's priority, and the longest wait goes from 25.01 ms to about 1.84 ms."

The tool results show what happened. The bad trace has 16 inversions, all tid 4 (prio 30) waiting on a mutex held by tid 2 (prio 10) while tid 3 (prio 20) ran, with waits from 11.43 ms to 25.01 ms. The worst is index 14 at 25.01 ms (25,014,000 ns), with 0 priority inheritance boosts in the whole trace. The fixed trace has 0 inversions, 40 boosts of tid 2 from prio 10 to prio 30, a worst mutex wait of 1,840,992 ns and 0 deadline misses in 300 loops. I replayed the four calls against the release binary and got the same results.

The run used `claude-opus-5-5` and took 6 turns, 17.9 s and 118,455 tokens. The full cleaned session is in [docs/mcp-session.md](docs/mcp-session.md).

## How it works

<img width="3200" height="2002" alt="ichnos as a snowy hill town: tracelogger on a QNX 8.0 target in QEMU sends trace.kev to ichnos-kev, which feeds ichnos-core (no I/O), then ichnos-report, then the ichnos-cli binary and the ichnos-wasm playground; the CLI serves the terminal viewer, the CI gate with JUnit, Perfetto export, an MCP server and md and json reports; kev-score grades 770 captures" src="docs/images/architecture.png" />

`ichnos-kev` reads the `.kev` file as a stream. `ichnos-core` turns events into inversions, boosts and latency statistics without any I/O. `ichnos-report` words a summary as the report, gate lines and headline cards, also without I/O. `ichnos-cli` handles files, output formats and exit codes. `ichnos-wasm` compiles the same reader, analysis and report text to WebAssembly for the playground, so the browser prints what the terminal prints.

The parser is written in Rust and never links `libtraceparser`, the QNX library affected by [CVE-2026-40272](https://www.cve.org/CVERecord?id=CVE-2026-40272), so it runs on any host with no QNX library. The approach follows trace-based inversion detection research on Linux ([Côté and Dagenais, 2016](https://doi.org/10.1155/2016/9467181)).

### Check the decoder yourself

The decoder is checked against `traceprinter`, the trace printer that ships with the QNX SDP. `fixtures/*.traceprinter.txt` hold its output for each committed capture, and the golden tests compare every event ichnos decodes with what `traceprinter` printed:

```sh
cargo test -p ichnos-kev --test golden --test golden_wide --test golden_ipc
```

It runs 15 tests in three files, and each file should end with a line like these:

```text
     Running tests/golden.rs
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
     Running tests/golden_ipc.rs
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
     Running tests/golden_wide.rs
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

## Run locally

You need a stable Rust toolchain (1.88 or newer; I last built and tested it with 1.100.0) on macOS, Linux or Windows, and no QNX installation. The fixtures are QEMU captures of the same program with a mutex that has no priority inheritance (`inversion-bad.kev`), one that has it (`inversion-fixed.kev`), a binary semaphore in its place (`inversion-sem.kev`), and native message passing on a fixed-priority or a default channel (`inversion-ipc-bad.kev`, `inversion-ipc-fixed.kev`). See [qnx/README.md](qnx/README.md).

```sh
cargo install --locked --path crates/ichnos-cli
ichnos report fixtures/inversion-bad.kev
ichnos tui fixtures/inversion-bad.kev
cargo test
```

Prebuilt binaries and other install routes: [docs/install.md](docs/install.md).

<details>
<summary>Serve or rebuild the playground yourself</summary>

The compiled WebAssembly and its bindings are committed in `playground/pkg`, so serving the page needs no Rust: `scripts/assemble-playground.sh` gathers the page, `pkg` and the samples into `playground/dist`. That is what `vercel.json` runs, so the repository deploys as a static site on Vercel as it is.

After changing the analysis, rebuild the WebAssembly and commit `playground/pkg` again (needs `rustup target add wasm32-unknown-unknown`; the script installs the matching `wasm-bindgen` CLI under `target/tools` on first run):

```sh
./scripts/build-playground.sh
npx --yes http-server playground/dist -p 8080
```

Then open http://localhost:8080. Any static file server works; the page needs no backend.

</details>

### Run with Docker

If you have Docker and no Rust toolchain, build the image once and mount a folder of traces at `/work`:

```sh
docker build -t ichnos .
docker run --rm -v "$PWD/fixtures:/work" ichnos report inversion-bad.kev
```

The image runs ichnos as a non-root user, and any other subcommand such as `inversions` or `gate` works in place of `report`.

## Build and run on QNX

The host tool needs no QNX. This section is for building the demo program for QNX 8.0, booting it in QEMU and recording new traces. The [codelab](https://ichnos.0xprabal.com/codelab/) walks through the same steps with screenshots and a troubleshooting table.

Get QNX SDP 8.0 free for non-commercial use at https://www.qnx.com/getqnx.

**Build**, in a shell with the SDP installed, from the repository root:

```sh
source ~/qnx800/qnxsdp-env.sh
make -C qnx/workload   # writes qnx/workload/nto/aarch64/le/ichnos-demo
```

**Run on target**, on any QNX 8.0 aarch64le board or VM you can copy files to. The three target lines are what `qnx/capture/capture.sh` writes into the QEMU image's start-up script, which runs them as root; I have not tried the copy steps over the network.

```sh
# host: copy the demo over (replace <target> with its address)
scp qnx/workload/nto/aarch64/le/ichnos-demo root@<target>:/tmp/ichnos-demo
# target, as root: record 8 s around one bad run
tracelogger -w -n 0 -s 8 -f /tmp/bad.kev &
sleep 1; /tmp/ichnos-demo --mode bad; wait
# host: fetch the trace and read it
scp root@<target>:/tmp/bad.kev . && ichnos report bad.kev
```

The steps below set up the container and QEMU and record all five fixtures in one go.

| | What I used |
| --- | --- |
| QNX version | QNX SDP 8.0.0 with a free non-commercial licence from myQNX |
| Target | QEMU aarch64le `virt` board, 2 CPUs, 1 GB (`qemu-system-aarch64 -machine virt-8.2 -cpu cortex-a710 -smp 2 -m 1G`, QEMU 11.1.3), image built with `mkqnximage --type=qemu --arch=aarch64le` |
| Toolchain | QNX recursive make calling `qcc -Vgcc_ntoaarch64 -EL -std=c++20` (the SDP's qcc driver, GCC 12.2.0) |
| Host | A Mac running the SDP inside QNX's [docker-mac](https://gitlab.com/qnx/projects/docker-mac) container (Ubuntu 22.04 base). The SDP host tools support Linux and Windows, not macOS |

1. Install QNX SDP 8.0 with the QNX Software Center using your myQNX licence. On a Mac, build and create QNX's docker-mac container (I changed its base image to Ubuntu 22.04, because the 20.04 base failed to build for me):

   ```sh
   git clone https://gitlab.com/qnx/projects/docker-mac.git
   cd docker-mac/docker-mac
   ./docker-build-qnx-image.sh
   ./docker-create-container.sh
   ```

   The capture script expects a running container named `qnx-build` (set `QNX_CONTAINER` for another name), your host `$HOME` mounted at `/home/$USER` inside it, and the SDP at `~/qnx800` (set `QNX_SDP` for another path under `$HOME`). `qnx/capture/capture.sh --help` and `qnx/capture/matrix.sh --help` list every option and environment variable.

2. Inside the container, add the QEMU target packages with the Software Center: `com.qnx.qnx800.target.qemuvirt`, `com.qnx.qnx800.target.driver.virtio.startup` and `com.qnx.qnx800.quickstart.qemu`. Step 2 of the codelab has the exact `qnxsoftwarecenter_clt` command, which keeps your password out of the shell history.

3. Install QEMU on the host (not in the container) and check it with `qemu-system-aarch64 --version`.

4. Build the demo by hand (optional; the capture script also builds it), inside the container:

   ```sh
   source ~/qnx800/qnxsdp-env.sh
   make -C qnx/workload
   ```

   This writes `qnx/workload/nto/aarch64/le/ichnos-demo` for aarch64le with QNX recursive make: `common.mk` holds the flags and the `PINFO` description, `ichnos-demo.use` the usage text, and there is one Makefile per OS, CPU and variant level. `make -C qnx/workload lint` needs no SDP and runs the same warnings and `clang-tidy` checks as CI. It needs Linux with `clang` and `clang-tidy`, as in CI. On macOS the SDK marks `sem_init` deprecated, so the build stops with `-Werror`; run it in a Linux container instead:

   ```sh
   docker run --rm -v "$PWD":/src -w /src ubuntu:24.04 sh -c \
     'apt-get update && apt-get install -y clang clang-tidy make && make -C qnx/workload lint'
   ```

   If `make` or `q++` hangs with no output inside the SDP container, `~/.qnx/license` is read-only there. Run `chmod -R u+w ~/.qnx` in the container and try again.

5. Build the image, boot it and record the traces, on the host:

   ```sh
   qnx/capture/capture.sh             # build, boot QEMU, record all five fixtures
   qnx/capture/capture.sh --runs 20   # 20 bad and 20 fixed runs, prints the spread
   ```

   The script builds the demo in the container, builds a QEMU image with `mkqnximage` whose boot script runs `tracelogger -w -n 0 -s 8` around each demo mode, boots it, pulls each `.kev` off the serial console as base64 and checks it with the SDP host `traceprinter`. `CAPTURE_TAGS=sem qnx/capture/capture.sh` records only the semaphore trace.

   To boot the image by hand on Apple Silicon, start from the command in the script's `boot_and_wait`, and pass the disk as `-drive file=output/disk-qemu.vmdk,format=vmdk,if=none,id=drv0` so QEMU does not open it as raw. Keep the disk device before the network device, and keep the `virtio-rng-device` line. The [codelab](https://ichnos.0xprabal.com/codelab/) step 2 has the full command.

6. Analyse a new trace on any host: `ichnos report fixtures/inversion-bad.kev`, or any `.kev` you recorded with `tracelogger -w`.

[qnx/README.md](qnx/README.md) describes the threads, the trace markers, each capture step and what the committed fixtures show.

## Project layout

```text
crates/
  ichnos-kev/     streaming .kev reader: header, per-CPU cursors, kernel calls, thread states
  ichnos-core/    analysis with no I/O: waits, inversions, stalls, boosts, latency, gate checks
  ichnos-report/  the report, gate and splash text, shared by the binary and the playground
  ichnos-cli/     the ichnos binary: report, inversions, baseline, gate, export, tui, mcp
  ichnos-wasm/    the same analysis for the browser playground
tools/kev-synth/  builds large synthetic traces for the speed test
tools/kev-score/  grades the repeat captures from qnx/capture/matrix.sh
fuzz/             libFuzzer targets for the reader and the analysis
fixtures/         five real QNX 8.0.0 captures, a stock boot capture and traceprinter output
qnx/workload/     the C++20 demo program for QNX (mutex, semaphore and message-passing modes)
qnx/capture/      builds the demo and the QEMU image, records and checks the fixtures and the stock-load captures
playground/       the static web page and its committed WebAssembly
codelab/          the codelab source and its images
docs/             install, terminal viewer, Perfetto, GitHub Action, MCP, real and large traces
action.yml        the GitHub Action
```

## Tests

```sh
cargo test
```

`cargo test --workspace` runs 323 Rust tests, and my latest run (9 Dec 2026) passed all 323. They include the golden tests against `traceprinter`, tests on malformed and randomly corrupted traces, and a harness that feeds a few thousand pseudo-random and mutated inputs to the reader and analysis on every run. `node --test playground/protocol.test.js playground/loader.test.js` runs the 12 playground tests. Two libFuzzer targets, `kev_reader` and `analyze`, live in [`fuzz/`](fuzz/README.md) and need a nightly toolchain.

CI runs on every push:

- Rust on Ubuntu and macOS: `cargo fmt --check`, `cargo clippy -D warnings` and `cargo test`.
- C++ format and lint for the QNX demo, with `clang-format` and `clang-tidy`.
- Playground: the 8 node tests, and a check that the committed WebAssembly reports exactly what the source reports on every fixture.
- Action self-test (the `action-selftest` job in [`ci.yml`](.github/workflows/ci.yml)): the gate passes on the fixed fixture and fails on the bad ones.
- Docker: `docker build .` builds the image from the [`Dockerfile`](Dockerfile).

## Deploy

- Playground: the repository deploys to Vercel as a static site as it is. [`vercel.json`](vercel.json) runs [`scripts/assemble-playground.sh`](scripts/assemble-playground.sh), which copies the page, the committed WebAssembly in `playground/pkg` and the sample traces into `playground/dist`. Nothing runs on a server.
- Releases: pushing a `v*` tag runs [`release.yml`](.github/workflows/release.yml), which builds archives for Linux (x86_64 and aarch64), macOS (x86_64 and Apple silicon) and Windows (x86_64). [docs/install.md](docs/install.md) covers installing them.

## Limits

- The fixtures are QEMU captures in software emulation, not hardware timings. The timer pulse jitters by several milliseconds, so compare bad against fixed from the same setup.
- It reports what the trace shows. It does not prove that a program has no inversion, and the trace cannot say which line of code held the lock.
- On stock QNX traces, priority that QNX passes through messages to `procnto` and driver servers is not reported yet ([docs/real-traces.md](docs/real-traces.md)).
- Memory grows with the number of findings, not with the trace size. I have not measured a large trace with few findings.
- ichnos runs on one thread.
- On QEMU, mutex wait times vary enough between runs that the gate's `mutex_wait_max_ns` check can fail on a stock load against a baseline of the same load and CPU count ([results](#measured-stock-qnx-under-heavy-load)).
- It does not yet act on the dropped-event records `tracelogger` writes when its buffers overflow, so a trace with lost events is analysed as if it were complete and can miss an inversion that fell in the gap.
- The playground cannot cancel an analysis. A newer file replaces an older one, but the older analysis still finishes in the worker before its result is dropped.

## What's next

- Report message-passing priority changes in stock traces (`procnto` and driver servers).
- Judge inversions through condition variables and longer chains under real load.
- Publish the crates on crates.io, so `cargo install ichnos-cli` works without a clone. They go up in dependency order: `ichnos-kev`, `ichnos-core`, `ichnos-report`, then `ichnos-cli`.
- Record the fixtures on real hardware, such as a Raspberry Pi 5, so the timings are no longer QEMU timings.

## Data and attribution

- The five `inversion-*.kev` fixtures are my own captures of the demo in `qnx/workload/` on QNX 8.0.0 in QEMU. Each `fixtures/*.traceprinter.txt` header shows the exact `tracelogger` command, and the file body is the output of the SDP host `traceprinter`.
- `fixtures/boot.kev` is my normal-mode capture (`tracelogger -s 2`) of stock QNX 8.0.0 in QEMU with no demo running ([docs/real-traces.md](docs/real-traces.md)).
- The Mars Pathfinder account is Glenn Reeves's, linked in [The problem](#the-problem).
- QNX is a trademark of BlackBerry Limited. Rust, WebAssembly, Perfetto and GitHub Actions logos in the built-with strip belong to their owners and are used only to name the tools ichnos works with.

## AI tools used

| Tool                                                   | What it does with ichnos                                                                                                                       | Can it change a number? |
| ------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------- |
| Any MCP client | Reads traces through `ichnos mcp`: summarizes them, lists and explains inversions, and runs the gate. ichnos tells the client in its `initialize` reply that every number must come from a tool. | No. ichnos computes every time, count and priority; the client only relays and explains them. |

ichnos itself contains no model. The analysis, the gate and the playground are plain code.

## License

Apache License 2.0. See [LICENSE](LICENSE).
