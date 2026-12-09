# QNX side

The QNX program and the script that records the trace fixtures under `fixtures/`.

## ichnos-demo (`workload/`)

A C++20 program that sets up a priority inversion on purpose, using native QNX calls. Its three SCHED_FIFO threads are pinned to CPU 0 with `ThreadCtl(_NTO_TCTL_RUNMASK)`:

| Thread | Priority | Does |
|--------|----------|------|
| low    | 10 | takes the shared mutex, spins 2 ms while holding it, rests 3 ms |
| medium | 20 | rests 15 ms, then burns CPU for 25 ms; never touches the mutex |
| high   | 30 | control loop: a `TimerCreate` pulse every 10 ms (`MsgReceivePulse` on a `ChannelCreate` channel), takes the mutex, works 200 us, releases it |

- `--mode bad` makes the mutex with `PTHREAD_PRIO_NONE`. When medium preempts low while low holds the mutex, high waits out the rest of medium's burst. QNX mutexes default to `PTHREAD_PRIO_INHERIT`, so bad mode has to ask for this on purpose.
- `--mode fixed` uses `PTHREAD_PRIO_INHERIT`. While high is blocked, low runs at priority 30, so high only waits for low's 2 ms critical section.
- `--lock sem` runs the same scenario on a binary POSIX semaphore (`sem_init` to 1, `sem_wait`, `sem_post`) in place of the mutex. See [Semaphore variant](#semaphore-variant---lock-sem).
- `--lock ipc` turns low into a message-passing server and has high send it a message in place of taking the mutex. `--mode` picks the server's channel flags. See [Message-passing variant](#message-passing-variant---lock-ipc).

Each run lasts 3 s and prints a summary line. The deadline is 5 ms, counted from the moment the control loop wakes. Low and medium busy-wait (`spin_for_us` in `qnx.hpp`) on purpose: they stand in for CPU work, and the scenario needs real contention for CPU 0. High spins only for its 200 us of work; between periods it blocks in `MsgReceivePulse` until the timer pulse arrives, with no busy-wait.

### Trace markers

The program writes user events with `TraceEvent()`. String events use `_NTO_TRACE_INSERTUSRSTREVENT` and integer events use `_NTO_TRACE_INSERTSUSEREVENT`, each carrying two values, `d0` and `d1`. traceprinter shows them as `USREVENT :EVENT:<code>`.

| Code | Kind | Payload |
|------|------|---------|
| 1  | string | `ichnos-demo <mode=bad\|mode=fixed\|lock=sem\|lock=ipc> period_us=10000 deadline_us=5000`, plus ` mode=bad\|mode=fixed` at the end for ipc |
| 2  | string | summary line (loops, misses, max wake, max lock wait, max response) |
| 10 | loop start | seq, wake latency in us (wake time minus ideal release) |
| 11 | loop end | seq, response in us (end minus wake) |
| 12 | deadline miss | seq, response in us |
| 20 / 21 / 22 | lock request / acquired / released | role (0 low, 1 medium, 2 high), seq |

With `--lock ipc`, 20 and 21 bracket high's `MsgSend` and 22 follows its 200 us of work. `TraceEvent` logs a string whose length is a multiple of 4 without its terminator, and traceprinter then shows raw words, so the program adds one trailing space to such strings.

## Build and capture

You need the `qnx-build` container running (QNX SDP 8.0.0, with host `$HOME` mounted at `/home/$USER`) and `qemu-system-aarch64` on the host.

```sh
qnx/capture/capture.sh
```

The script:

1. Builds `workload/nto/aarch64/le/ichnos-demo` with QNX recursive make (`qcc -Vgcc_ntoaarch64 -EL`) inside the container.
2. Builds a QEMU aarch64le image with `mkqnximage` in `capture/vm/`, which git ignores. The image copies the binary to `/data`. At boot it waits 10 s, then runs `tracelogger -w -n 0 -s 8` around `ichnos-demo --mode bad`, again around `--mode fixed`, `--lock sem`, `--lock ipc --mode bad` and `--lock ipc --mode fixed`, and prints each `.kev` file as base64 between markers. `-n 0` lifts tracelogger's buffer cap and 8 s outlasts the run, so the run-end marker is always in the trace. The committed bad, fixed and semaphore fixtures were recorded before `-n 0` was added, with `tracelogger -w -s 6`; each `fixtures/*.traceprinter.txt` header shows the exact command.
3. Boots the image on the host with `qemu-system-aarch64 -machine virt-8.2 -cpu cortex-a710 -smp 2 -m 1G` (I used QEMU 11.1.3) and waits up to `BOOT_TIMEOUT` seconds (default 600).
4. Decodes `fixtures/inversion-{bad,fixed,sem,ipc-bad,ipc-fixed}.kev`, then checks each one with the SDP host `traceprinter`. The check passes only if the trace parses and contains this program's start and end markers.

You can run it again. Each run rebuilds the image and overwrites the fixtures. `CAPTURE_TAGS` picks the runs: `CAPTURE_TAGS=sem qnx/capture/capture.sh` records only the semaphore trace and `CAPTURE_TAGS="ipc-bad ipc-fixed"` only the two message-passing ones, leaving the others alone. The bad, fixed and sem fixtures were recorded with the older `-s 6` and no `-n`. All fixtures are wide-mode captures, and `fixtures/inversion-*.traceprinter.txt` hold the output of the SDP host `traceprinter -f <trace>` that the `ichnos-kev` golden tests compare against.

### Repeated runs

```sh
qnx/capture/capture.sh --runs 20
```

This runs bad and fixed 20 times each in one boot, alternating, and leaves the fixtures alone. Each trace goes to `capture/out/<mode>-<n>.kev` (git ignores it) and is checked with `traceprinter`. Then the script prints min, median and max of the numbers from the program's own summary lines (`capture/out/summary.txt`). `BOOT_TIMEOUT` defaults to 600 s plus 120 s per run.

To build the program by hand inside the container, run `source ~/qnx800/qnxsdp-env.sh`, then `make -C qnx/workload`. `make -C qnx/workload lint` needs no SDP: it runs the host compiler's warnings and `clang-tidy` against the stand-in QNX headers in `workload/host/`, as CI does.

## What the committed fixtures show

| | bad | fixed |
|---|---|---|
| deadline misses (of 300 loops) | 16 | 0 |
| max lock wait of high | 25,057 us | 1,871 us |
| max response | 25,271 us | 2,081 us |
| high blocked on mutex (THMUTEX) | 37 times | 40 times |
| low seen running at priority 30 | never | 40 times |

In the bad trace, high goes into THMUTEX and then medium (priority 20) runs straight after. In the fixed trace, low runs at priority 30 straight after, releases the mutex and drops back to 10.

## Semaphore variant (`--lock sem`)

A POSIX semaphore has no owner. When high blocks in `sem_wait` (state `THSEM`) while low has taken the semaphore, the kernel has no thread to boost, so `--mode` has no effect and the run-start marker says `lock=sem` instead. Medium preempts low as in bad mode, and high waits out the rest of medium's burst. No inheritance setting fixes this; the fix is a mutex with `PTHREAD_PRIO_INHERIT`, which is `--mode fixed`.

In `fixtures/inversion-sem.kev` the program reports 12 deadline misses in 300 loops and a worst lock wait of 25,067 us. ichnos finds no mutex inversion there and reports semaphore stalls instead: a waiter in `SEM` while a thread below it runs on a CPU its process has used, and a thread of its process below that one is Ready (the likely holder, preempted). It finds 13:

- 12 where medium (tid 3, priority 20) ran on CPU 0 while low (tid 2, priority 10) sat Ready, worst 25.02 ms;
- one 992 ns piece where another process's priority 21 thread ran on CPU 1, which the demo's main thread had used.

`--min-inversion` hides short stalls too, and `--fail-on-inversion` adds a `no_sem_stalls` gate check for traces that wait on semaphores.

## Message-passing variant (`--lock ipc`)

QNX servers receive on channels. By default a server thread runs at the priority of the client whose message it received (priority inheritance over `MsgSend`/`MsgReceive`); a channel created with `_NTO_CHF_FIXED_PRIORITY` turns that off. With `--lock ipc`, low (priority 10) is a server on its own channel: `MsgReceive`, spin 2 ms, `MsgReply`. High connects with `ConnectAttach` and does one `MsgSend` per period where it took the mutex before. Medium bursts as before.

- `--mode bad` creates the channel with `_NTO_CHF_FIXED_PRIORITY`. The server picks up high's message at priority 10, medium preempts it, and high waits in `REPLY` for the rest of medium's burst. When high sends before the server has called `MsgReceive` again, high waits in `SEND` instead.
- `--mode fixed` creates it with no flags. The server picks up the message at priority 30, runs ahead of medium and replies within about 2 ms.

| | ipc bad | ipc fixed |
|---|---|---|
| deadline misses | 72 of 299 loops | 0 of 300 |
| max wait for the reply | 27,124 us | 2,098 us |
| max response | 27,340 us | 2,338 us |

In `fixtures/inversion-ipc-bad.kev` ichnos reports 74 message-passing inversions: client tid 4 (priority 30) waiting on server tid 2 (priority 10) on channel 1 through connection 0x40000001. 71 of them are medium's bursts (tid 3, priority 20, CPU 0), worst 25.05 ms; 3 are pieces under 0.2 ms where priority 21 threads of other processes ran. In `fixtures/inversion-ipc-fixed.kev` it reports none and one server boost, tid 2 from priority 10 to 30. QNX leaves the server at the inherited 30 while it waits in `RECEIVE` again, so only the first message shows the rise.

The demo's server passes no info buffer to `MsgReceive`, so the receive exit does not name the client. ichnos takes the server from the thread that leaves `RECEIVE` inside the client's `MSG_SENDV` on the same CPU, and for a client in `SEND` the thread last seen receiving on the channel that connection reached before. procnto (pid 1) is not counted as a server: it always runs a call at its caller's priority. `--fail-on-inversion` adds a `no_ipc_inversions` gate check for runs with message waits whose server waited below its client.

## Run-to-run spread

`capture.sh --runs 20` in one boot, 20 runs of each mode, min / median / max:

| | bad | fixed |
|---|---|---|
| max lock wait of high | 25,038 / 25,054 / 25,396 us | 1,398 / 1,716.5 / 1,931 us |
| deadline misses (of 300 loops) | 12 / 15.5 / 21 | 0 / 0 / 0 |
| max response | 25,255 / 25,269.5 / 25,628 us | 1,610 / 1,939 / 2,143 us |

Every bad run misses deadlines and every fixed run misses none. The worst lock wait in bad tracks medium's 25 ms burst; in fixed it stays near low's 2 ms critical section. The committed fixtures sit inside these ranges. The spread is from QEMU software emulation (see below), so only the gap between bad and fixed carries meaning.

## Caveat: timings are relative

QEMU runs here in software emulation (TCG) on a Mac, not on real hardware. The timer pulse jitters by several milliseconds (wake latency reaches about 7 ms in fixed mode, where no loop overruns; in bad mode a 25 ms overrun also delays the next wake-up, up to 16.7 ms in the committed fixture). That is why the deadline counts from wake-up. Compare bad against fixed from the same setup; do not read any number here as a hardware latency.
