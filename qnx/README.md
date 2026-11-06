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

Each run lasts 3 s and prints a summary line. The deadline is 5 ms, counted from the moment the control loop wakes.

### Trace markers

The program writes user events with `TraceEvent()`. String events use `_NTO_TRACE_INSERTUSRSTREVENT` and integer events use `_NTO_TRACE_INSERTSUSEREVENT`, each carrying two values, `d0` and `d1`. traceprinter shows them as `USREVENT :EVENT:<code>`.

| Code | Kind | Payload |
|------|------|---------|
| 1  | string | `ichnos-demo mode=<bad\|fixed> period_us=10000 deadline_us=5000` |
| 2  | string | summary line (loops, misses, max wake, max lock wait, max response) |
| 10 | loop start | seq, wake latency in us (wake time minus ideal release) |
| 11 | loop end | seq, response in us (end minus wake) |
| 12 | deadline miss | seq, response in us |
| 20 / 21 / 22 | lock request / acquired / released | role (0 low, 1 medium, 2 high), seq |

## Build and capture

You need the `qnx-build` container running (QNX SDP 8.0, with host `$HOME` mounted at `/home/$USER`) and `qemu-system-aarch64` on the host.

```sh
qnx/capture/capture.sh
```

The script:

1. Builds `workload/build/ichnos-demo` with `q++ -Vgcc_ntoaarch64le` inside the container.
2. Builds a QEMU aarch64le image with `mkqnximage` in `capture/vm/`, which git ignores. The image copies the binary to `/data`. At boot it waits 10 s, then runs `tracelogger -w -s 6` around `ichnos-demo --mode bad` and again around `--mode fixed`, and prints each `.kev` file as base64 between markers.
3. Boots the image on the host with QEMU and waits up to `BOOT_TIMEOUT` seconds (default 600).
4. Decodes `fixtures/inversion-bad.kev` and `fixtures/inversion-fixed.kev`, then checks each one with the SDP host `traceprinter`. The check passes only if the trace parses and contains this program's start and end markers.

You can run it again. Each run rebuilds the image and overwrites both fixtures. Both fixtures are wide-mode captures, and `fixtures/inversion-{bad,fixed}.traceprinter.txt` hold the `traceprinter` output that the `ichnos-kev` golden tests compare against.

### Repeated runs

```sh
qnx/capture/capture.sh --runs 20
```

This runs bad and fixed 20 times each in one boot, alternating, and leaves the fixtures alone. Each trace goes to `capture/out/<mode>-<n>.kev` (git ignores it) and is checked with `traceprinter`. Then the script prints min, median and max of the numbers from the program's own summary lines (`capture/out/summary.txt`). `BOOT_TIMEOUT` defaults to 600 s plus 120 s per run.

To build the program by hand inside the container, source `qnxsdp-env.sh` and run `make -C qnx/workload`.

## What the committed fixtures show

| | bad | fixed |
|---|---|---|
| deadline misses (of 300 loops) | 16 | 0 |
| max lock wait of high | 25,057 us | 1,871 us |
| max response | 25,271 us | 2,081 us |
| high blocked on mutex (THMUTEX) | 37 times | 40 times |
| low seen running at priority 30 | never | 40 times |

In the bad trace, high goes into THMUTEX and then medium (priority 20) runs straight after. In the fixed trace, low runs at priority 30 straight after, releases the mutex and drops back to 10.

## Run-to-run spread

`capture.sh --runs 20` in one boot, 20 runs of each mode, min / median / max:

| | bad | fixed |
|---|---|---|
| max lock wait of high | 25,038 / 25,054 / 25,396 us | 1,398 / 1,716.5 / 1,931 us |
| deadline misses (of 300 loops) | 12 / 15.5 / 21 | 0 / 0 / 0 |
| max response | 25,255 / 25,269.5 / 25,628 us | 1,610 / 1,939 / 2,143 us |

Every bad run misses deadlines and every fixed run misses none. The worst lock wait in bad tracks medium's 25 ms burst; in fixed it stays near low's 2 ms critical section. The committed fixtures sit inside these ranges. The spread is from QEMU software emulation (see below), so only the gap between bad and fixed carries meaning.

## Caveat: timings are relative

QEMU runs here in software emulation (TCG) on a Mac, not on real hardware. The timer pulse jitters by several milliseconds (wake latency reaches about 7 ms in both modes). That is why the deadline counts from wake-up. Compare bad against fixed from the same setup; do not read any number here as a hardware latency.
