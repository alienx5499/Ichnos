summary: Record a QNX 8.0 trace with tracelogger, find a priority inversion in it with ichnos, fix it with priority inheritance and stop it from coming back in CI.
id: qnx-priority-inversion-ichnos
categories: QNX, Embedded, Real-time, Tracing
environments: Web
status: Draft
authors: Prabal Patra

# Find a priority inversion on QNX with tracelogger and ichnos

## Overview
Duration: 04:00

In this codelab you run a small QNX program that causes a priority inversion on purpose, record it with `tracelogger`, and then find the inversion twice: once by reading the raw trace with `traceprinter`, and once with `ichnos`, a host tool I wrote that names the mutex, the owner, the waiter and the medium-priority thread that ran. Then you fix the program with priority inheritance, confirm the fix in a second trace, and add a CI gate that fails the build if the inversion comes back.

### What priority inversion is

![A messenger with a flag waits at a one-lane bridge while an ox caravan blocks the traveller on it](../docs/img/problem.webp)

Three threads share one CPU. A low-priority thread takes a mutex. A high-priority thread wakes up and needs the same mutex, so it blocks and waits for the low thread to release it. Before the low thread can finish, a medium-priority thread becomes ready. It does not need the mutex, but it outranks the low thread, so it runs. Now the high thread is waiting on the medium thread, which it should always beat. That is a priority inversion, and it lasts as long as the medium thread keeps the CPU.

### What you will learn

* How the demo program sets up the inversion with native QNX calls.
* How to record a wide-mode trace with `tracelogger -w` on a QEMU target.
* How to spot the inversion in `traceprinter` output.
* How to let `ichnos` find and measure every inversion in the trace.
* How `PTHREAD_PRIO_INHERIT` fixes it, and what the boost looks like in the trace.
* How to gate CI with `ichnos baseline` and `ichnos gate`.

### What you need

* A stable Rust toolchain and a clone of the ichnos repository. Steps 5 to 8 use the two trace files committed in `fixtures/`, so you can do them without any QNX installation.
* For steps 2 to 4 only: QNX SDP 8.0 (a free non-commercial licence is available from myQNX), Docker, and `qemu-system-aarch64` on your host.

Positive
: If you only want to see the analysis, skip to step 5. The committed fixtures are real captures from the setup in steps 2 to 4.

## Set up QNX SDP 8.0 and a QEMU target
Duration: 15:00

The capture setup has two halves: the QNX SDP runs inside a Linux container, and QEMU runs on your host.

### Install the SDP

Follow the official QNX installation guide in the QNX SDP 8.0 documentation at [qnx.com/developers/docs/8.0](https://www.qnx.com/developers/docs/8.0/) to install QNX SDP 8.0 with the QNX Software Center, using your myQNX licence. I run the SDP in a Docker container with an Ubuntu 22.04 base, installed at `~/qnx800`.

On a Mac I use QNX's own Docker setup from [gitlab.com/qnx/projects/docker-mac](https://gitlab.com/qnx/projects/docker-mac). Clone it, then from its `docker-mac` folder build the image and create the container (the container mounts your Mac's home folder):

```sh
git clone https://gitlab.com/qnx/projects/docker-mac.git
cd docker-mac/docker-mac
./docker-build-qnx-image.sh
./docker-create-container.sh
```

I changed the Dockerfile's base image to Ubuntu 22.04, because the Ubuntu 20.04 base failed to build on my machine.

The repository's capture script expects:

* a running container named `qnx-build` (override with `QNX_CONTAINER`),
* your host `$HOME` mounted at `/home/$USER` inside the container,
* the SDP environment script at `~/qnx800/qnxsdp-env.sh` inside the container.

Check that the container is up and the SDP tools are on the path:

```sh
docker exec -it qnx-build bash
. ~/qnx800/qnxsdp-env.sh
```

### Add the QEMU target packages

The target image needs the QEMU virt board support and the virtio startup driver. Install these packages with the QNX Software Center:

* `com.qnx.qnx800.target.qemuvirt`
* `com.qnx.qnx800.target.driver.virtio.startup`
* `com.qnx.qnx800.quickstart.qemu`

From the command-line Software Center inside the container (it asks for your myQNX login):

```sh
qnxsoftwarecenter_clt -myqnx.user <your myQNX email> -myqnx.password <your password> \
  -destination ~/qnx800 \
  -installPackage com.qnx.qnx800.target.qemuvirt,com.qnx.qnx800.target.driver.virtio.startup,com.qnx.qnx800.quickstart.qemu
```

### Install QEMU on the host

You need `qemu-system-aarch64` on the host (not in the container). Install it with your package manager and check it runs:

```sh
qemu-system-aarch64 --version
```

### Build a target image

`mkqnximage` builds a bootable QEMU image. Run it inside the container, in an empty working directory under your home directory:

```sh
mkqnximage --type=qemu --arch=aarch64le --ssh-ident=none --noprompt --clean
```

It writes `output/ifs.bin` and `output/disk-qemu.vmdk`. You will rebuild it in step 3 once the demo binary exists, so it can copy the binary into the image.

### Boot it

From the same directory, on the host, boot the image with QEMU. This is the command `qnx/capture/capture.sh` uses: an aarch64 `virt` machine with two Cortex-A710 cores and 1 GB of RAM.

```sh
qemu-system-aarch64 -machine virt-8.2 -cpu cortex-a710 -smp 2 -m 1G \
    -drive file=output/disk-qemu.vmdk,if=none,id=drv0 -device virtio-blk-device,drive=drv0 \
    -netdev user,id=net0 -device virtio-net-device,netdev=net0 \
    -object rng-random,filename=/dev/urandom,id=rng0 -device virtio-rng-device,rng=rng0 \
    -kernel output/ifs.bin -nographic
```

The QNX console appears in your terminal. Quit QEMU with `Ctrl+A`, then `X`.

## Build and run the demo workload
Duration: 12:00

The demo program lives in `qnx/workload/src/`. It is about 400 lines of C++20, headers included, that use native QNX calls directly.

### The three threads

| Thread | Priority | Does |
|--------|----------|------|
| low    | 10 | takes the shared mutex, spins 2 ms while holding it, rests 3 ms |
| medium | 20 | rests 15 ms, then burns CPU for 25 ms; never touches the mutex |
| high   | 30 | control loop: a `TimerCreate` pulse every 10 ms (`MsgReceivePulse` on a `ChannelCreate` channel), takes the mutex, works 200 us, releases it |

All three are `SCHED_FIFO` threads. Each one pins itself to CPU 0, so they really compete for one core even on a two-core target:

```cpp
void pin_to_cpu0() {
    if (ThreadCtl(_NTO_TCTL_RUNMASK, reinterpret_cast<void *>(0x1)) == -1) die("ThreadCtl(RUNMASK)", errno);
}
```

The high thread has a 5 ms deadline, counted from the moment it wakes. Each run lasts 3 s, which is 300 loops.

### Bad mode and fixed mode

The only difference between the two modes is the mutex protocol:

```cpp
Shared shared(fixed ? PTHREAD_PRIO_INHERIT : PTHREAD_PRIO_NONE);
```

and the mutex wrapper in `qnx.hpp` sets it explicitly:

```cpp
// Mutex with an explicit protocol. QNX defaults to PTHREAD_PRIO_INHERIT, so the
// "bad" mode must ask for PTHREAD_PRIO_NONE on purpose.
class Mutex {
   public:
    explicit Mutex(int protocol) {
        pthread_mutexattr_t attr;
        pthread_mutexattr_init(&attr);
        if (int err = pthread_mutexattr_setprotocol(&attr, protocol)) die("pthread_mutexattr_setprotocol", err);
        if (int err = pthread_mutex_init(&mutex_, &attr)) die("pthread_mutex_init", err);
        pthread_mutexattr_destroy(&attr);
    }
```

* With `PTHREAD_PRIO_NONE` (`--mode bad`), the low thread keeps priority 10 while it holds the mutex. When medium preempts it, high waits out the rest of medium's 25 ms burst.
* With `PTHREAD_PRIO_INHERIT` (`--mode fixed`), the kernel raises the low thread to the priority of the highest thread blocked on the mutex (30) until it unlocks. Medium cannot preempt it, so high waits only for low's 2 ms critical section.

Negative
: QNX mutexes already default to `PTHREAD_PRIO_INHERIT`. The bad mode has to ask for `PTHREAD_PRIO_NONE` on purpose. In real code, inversions like this usually come from a mutex attribute someone set explicitly, or from a lock that is not a mutex at all, such as a semaphore or a spin on a flag, where the kernel cannot know who the owner is.

### The trace markers

The program writes its own events into the trace with `TraceEvent()`, so the host tools can tie kernel events to the program's loop. `traceprinter` shows them as `USREVENT :EVENT:<code>`.

| Code | Kind | Payload |
|------|------|---------|
| 1  | string | `ichnos-demo mode=<bad\|fixed> period_us=10000 deadline_us=5000` |
| 2  | string | summary line (loops, misses, max wake, max lock wait, max response) |
| 10 | loop start | seq, wake latency in us (wake time minus ideal release) |
| 11 | loop end | seq, response in us (end minus wake) |
| 12 | deadline miss | seq, response in us |
| 20 / 21 / 22 | lock request / acquired / released | role (0 low, 1 medium, 2 high), seq |

### Build it

Inside the container, from the repository root:

```sh
. ~/qnx800/qnxsdp-env.sh
make -C qnx/workload
```

The Makefile calls `q++ -Vgcc_ntoaarch64le -std=c++20 -D_QNX_SOURCE -O2 -Wall -Wextra -Werror` and writes `qnx/workload/build/ichnos-demo`.

### Put it on the target

`mkqnximage` picks up extra files from `local/snippets/` in its working directory. Create `local/snippets/data_files.custom` there with one line that copies the binary to `/data` (use the path to your clone as the container sees it):

```text
[perms=0755] ichnos-demo=/home/<you>/path/to/ichnos/qnx/workload/build/ichnos-demo
```

Rebuild the image with the same `mkqnximage` command as in step 2 and boot it again.

### Run both modes

At the target shell:

```sh
/data/ichnos-demo --mode bad
/data/ichnos-demo --mode fixed
```

Each run prints its start line and, after 3 s, a summary. These are the summary lines from the runs behind the committed fixtures:

```text
ichnos-demo mode=bad loops=300 misses=16 max_wake_us=16708 max_lock_wait_us=25057 max_response_us=25271
ichnos-demo mode=fixed loops=300 misses=0 max_wake_us=6997 max_lock_wait_us=1871 max_response_us=2081
```

Bad mode missed 16 deadlines and the high thread once waited 25 ms for the lock. Fixed mode missed none. The summary tells you that something is wrong, but not why. The trace will.

## Record traces with tracelogger
Duration: 08:00

`tracelogger` records kernel events into a `.kev` file. Use wide mode, `-w`. In wide mode each thread event carries the thread's priority and scheduling policy, and each `SYNC_MUTEX_LOCK` kernel call carries the mutex address (`sync_p`) and its current owner. Without those fields you cannot say which mutex a thread blocked on, or who held it.

At the target shell, start the logger in the background, give it a second to start, run the workload, and wait for the logger to finish:

```sh
tracelogger -w -s 6 -f /tmp/bad.kev &
sleep 1
/data/ichnos-demo --mode bad
wait
```

`-s 6` stops logging after 6 seconds, which covers the 3 s run with room on both sides. Repeat with `/tmp/fixed.kev` and `--mode fixed`.

### Copy the traces off the target

The capture script copies each trace over the serial console, so it needs no network setup: it prints the file as base64 between two marker lines, and the host decodes it.

```sh
echo ===ICHNOS-KEV-BEGIN-bad===
base64 /tmp/bad.kev
echo ===ICHNOS-KEV-END-bad===
```

On the host, with the QEMU console saved to `console.log`:

```sh
tr -d '\r' <console.log \
    | sed -n '/^===ICHNOS-KEV-BEGIN-bad===$/,/^===ICHNOS-KEV-END-bad===$/p' \
    | sed '1d;$d' | base64 --decode >inversion-bad.kev
```


### Or let the script do steps 3 and 4

`qnx/capture/capture.sh` does all of this in one go: it builds the workload in the container, writes `data_files.custom` and a `post_start.custom` snippet that runs both modes under `tracelogger -w -s 6` at boot, builds the image, boots QEMU, decodes both traces into `fixtures/`, and checks each one with the host `traceprinter`.

```sh
qnx/capture/capture.sh
```

With `--runs 20` it records 20 runs of each mode in one boot into `qnx/capture/out/` and prints the spread of the summary numbers, without touching the fixtures.

## Read the raw trace with traceprinter
Duration: 10:00

`traceprinter` is the SDP host tool that turns a `.kev` file into text. Inside the container:

```sh
traceprinter -f fixtures/inversion-bad.kev
```

The repository keeps that output in `fixtures/inversion-bad.traceprinter.txt`. The header confirms how the trace was recorded:

```text
         TRACE_SYSNAME:: QNX
     TRACE_SYS_RELEASE:: 8.0.0
         TRACE_MACHINE:: QEMU_virt
TRACE_TRACELOGGER_ARGS:: tracelogger -w -s 6 -f /tmp/bad.kev
```

The file has about 40,000 lines. To find inversions by hand, look for the high thread entering the `THMUTEX` state (blocked on a mutex). The demo runs as pid 569362 in this trace, and the high thread is tid 4:

```sh
grep -n 'THMUTEX.*pid:569362 tid:4' fixtures/inversion-bad.traceprinter.txt
```

Here is the first hit with the events just before and after it:

```text
t:0x30077729 CPU:00 THREAD          :THRUNNING          pid:569362 tid:4 priority:30 policy:1
t:0x3007795b CPU:00 COMM            :REC_PULSE          scoid:0x00010001 pid:569362
...
t:0x30077ad2 CPU:00 USREVENT        :EVENT:10          , d0:0x00000006 d1:0x00000d08
t:0x30077b4f CPU:00 USREVENT        :EVENT:20          , d0:0x00000002 d1:0x00000006
t:0x30077c88 CPU:00 KER_CALL        :SYNC_MUTEX_LOCK/80
                    sync_p:0x0000001ecbaf8af0
                     count:-1879048192
                     owner:806486018
t:0x300780ed CPU:00 THREAD          :THMUTEX            pid:569362 tid:4 priority:30 policy:1
t:0x300780ed CPU:00 THREAD          :THRUNNING          pid:569362 tid:3 priority:20 policy:1
```

Read it top to bottom:

1. The high thread (tid 4, priority 30) wakes on its timer pulse.
2. It writes marker 10 (loop start, seq 6) and marker 20 (lock request, role 2 = high, seq 6).
3. It calls `SYNC_MUTEX_LOCK` on the mutex at `0x1ecbaf8af0`. The `owner` field is 806486018, which is `0x30120002`; its low 16 bits give the owner's thread id, tid 2, the low thread.
4. The kernel blocks tid 4 in `THMUTEX`, and on the same timestamp it runs tid 3 at priority 20: the medium thread.

The low thread holds the mutex, the high thread waits for it, and the medium thread has the CPU. That is the inversion. To learn how long it lasted you would have to scroll forward until tid 4 runs again and convert the cycle counter (`TRACE_CYCLES_PER_SEC:: 62500000`) to time, then repeat that for every `THMUTEX` hit. The next step does that for you.

## Let ichnos find it
Duration: 08:00

`ichnos` parses the `.kev` file directly, so it runs anywhere Rust does and needs no SDP. From the repository root, install it:

```sh
cargo install --path crates/ichnos-cli
```

You can also run it without installing, with `cargo run -q -p ichnos-cli -- <args>`. The outputs below come from that.

### The report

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
  kind       waits  worst     object        waiter         holder         at
  mutex      37     25.03 ms  0x1ecbaf8af0  tid 4 prio 30  tid 2 prio 10  3.967 s
  semaphore  0      -         -             -              -              -
```

What each part tells you:

* **process**: ichnos picked the process that wrote the run-start marker (code 1). Use `--pid N` or `--all` to choose another.
* **Priority inversions**: the same story you found by hand, for all 16 episodes, each with the mutex, the owner, the waiter, the medium thread that ran, and how long it lasted. The first row, at 1.079 s, is the excerpt from step 5.
* **Priority inheritance boosts: 0**: the kernel never raised the owner's priority. That points straight at the mutex protocol.
* **Marker latency**: built from the program's own markers. 16 deadline misses, the same count as the inversions, and a p99 response of 23.72 ms against a 5 ms deadline.
* **Worst sync waits**: the high thread blocked on this mutex 37 times. Only 16 of those were inversions; in the other 21, no medium thread ran while the high thread waited.

### One line per inversion

```sh
ichnos inversions fixtures/inversion-bad.kev
```

```text
at 1.079 s for 20.42 ms: mutex 0x1ecbaf8af0, owner tid 2 prio 10, waiter tid 4 prio 30, medium tid 3 prio 20 on cpu 0
at 1.249 s for 15.26 ms: mutex 0x1ecbaf8af0, owner tid 2 prio 10, waiter tid 4 prio 30, medium tid 3 prio 20 on cpu 0
at 1.329 s for 20.42 ms: mutex 0x1ecbaf8af0, owner tid 2 prio 10, waiter tid 4 prio 30, medium tid 3 prio 20 on cpu 0
...
at 4.020 s for 14.69 ms: mutex 0x1ecbaf8af0, owner tid 2 prio 10, waiter tid 4 prio 30, medium tid 3 prio 20 on cpu 0
```

This form is easy to `grep` or count. Add `--min-inversion 100us` to hide short episodes.

### Other formats

`ichnos report --format md` prints the same report as Markdown, ready for a pull request comment. `--format json` prints every field, including the rows the text report shortens.

Negative
: The fixture timings come from QEMU software emulation on a Mac, not real hardware. The timer pulse alone jitters by several milliseconds. Compare bad against fixed from the same setup, and do not read any number here as a hardware latency.

## Fix it with priority inheritance
Duration: 06:00

![The traveller on the bridge walks on stilts as tall as the messenger, so the caravan no longer blocks him](../docs/img/fixed.webp)

The fix is one argument: create the mutex with `PTHREAD_PRIO_INHERIT`, which is also the QNX default. In the demo that is `--mode fixed`. In your own code, either remove the `pthread_mutexattr_setprotocol(&attr, PTHREAD_PRIO_NONE)` call or set `PTHREAD_PRIO_INHERIT` explicitly.

Now run ichnos on the fixed trace:

```sh
ichnos report fixtures/inversion-fixed.kev
```

```text
ichnos report: fixtures/inversion-fixed.kev
  trace: QNX 8.0.0 QEMU_virt, 2 CPU(s), 21081 events over 6.003 s
  process: pid 602130 (data/ichnos-demo)
  run: ichnos-demo mode=fixed period_us=10000 deadline_us=5000

Priority inversions: 0

Priority inheritance boosts: 40
  mutex         owner                for waiter     at
  0x48cac41c40  tid 2 prio 10 -> 30  tid 4 prio 30  1.045 s
  0x48cac41c40  tid 2 prio 10 -> 30  tid 4 prio 30  1.105 s
  0x48cac41c40  tid 2 prio 10 -> 30  tid 4 prio 30  1.113 s
  ...
  0x48cac41c40  tid 2 prio 10 -> 30  tid 4 prio 30  2.524 s
  ... 20 more (see --format json)

Marker latency: 300 loops, 0 deadline misses
  metric        count  p50       p90       p99      max
  wake latency  300    3.49 ms   5.84 ms   6.81 ms  7.00 ms
  response      300    212.1 us  265.2 us  1.58 ms  2.08 ms
  lock wait     472    3.0 us    12.0 us   1.31 ms  1.87 ms

Worst sync waits
  kind       waits  worst    object        waiter         holder         at
  mutex      40     1.84 ms  0x48cac41c40  tid 4 prio 30  tid 2 prio 10  2.524 s
  semaphore  0      -        -             -              -              -
```

* **0 inversions** and **0 deadline misses**.
* **40 boosts**: every time the high thread blocked on the mutex (40 waits), the kernel raised the owner, tid 2, from priority 10 to 30.
* The worst mutex wait dropped from 25.03 ms to 1.84 ms, close to the low thread's 2 ms critical section.

`ichnos inversions fixtures/inversion-fixed.kev` prints nothing and exits 0.

### The boost in the raw trace

Here is the same moment as step 5, in `fixtures/inversion-fixed.traceprinter.txt`:

```text
t:0x4f2a0801 CPU:00 KER_CALL        :SYNC_MUTEX_LOCK/80
                    sync_p:0x00000048cac41c40
                     count:-2147483648
                     owner:806486018
t:0x4f2a0ce3 CPU:00 THREAD          :THREADY            pid:602130 tid:2 priority:30 policy:1
t:0x4f2a0d60 CPU:00 THREAD          :THMUTEX            pid:602130 tid:4 priority:30 policy:1
t:0x4f2a0d9e CPU:00 THREAD          :THRUNNING          pid:602130 tid:2 priority:30 policy:1
t:0x4f2a0e5a CPU:00 USREVENT        :EVENT:22           STR:"", d0:0x00000000 d1:0x00000002
t:0x4f2a0f15 CPU:00 KER_CALL        :SYNC_MUTEX_UNLOCK/81
...
t:0x4f2a108c CPU:00 THREAD          :THREADY            pid:602130 tid:4 priority:30 policy:1
t:0x4f2a1109 CPU:00 THREAD          :THRUNNING          pid:602130 tid:2 priority:10 policy:1
```

The high thread blocks, and this time the thread that runs next is tid 2 at priority 30, not the medium thread. The low thread finishes its critical section (marker 22, role 0 = low), unlocks, the high thread becomes ready, and tid 2 drops back to priority 10.

## Stop the regression in CI
Duration: 10:00

A fix is only safe if something notices when it is undone. `ichnos gate` compares candidate traces against a baseline from known-good traces and exits non-zero on a regression.

### Record a baseline

```sh
ichnos baseline fixtures/inversion-fixed.kev -o baseline.json
```

```text
ichnos: baseline of 1 trace(s) written to baseline.json
```

The baseline keeps the median and worst value of each metric. Pass several traces to smooth out run-to-run noise.

### Gate a trace

Gate the bad trace against that baseline, failing on any inversion and writing a JUnit report:

```sh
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

The exit code is 1. The fixed trace against the same baseline passes:

```sh
ichnos gate fixtures/inversion-fixed.kev --baseline baseline.json --fail-on-inversion --junit ichnos-gate.xml
```

```text
ichnos gate: 1 candidate trace(s)
  result  check                detail
  pass    no_inversions        no priority inversion in 1 run(s)
  pass    waits_resolved       every mutex wait judged in 1 run(s)
  pass    inversions           median 0 (worst 0) vs baseline median 0, limit 0
  pass    worst_inversion_ns   median 0 ns (worst 0 ns) vs baseline median 0 ns, limit 0 ns
  pass    deadline_misses      median 0 (worst 0) vs baseline median 0, limit 0
  pass    response_p99_ns      median 1.58 ms (worst 1.58 ms) vs baseline median 1.58 ms, limit 1.90 ms
  pass    response_max_ns      median 2.08 ms (worst 2.08 ms) vs baseline median 2.08 ms, limit 2.50 ms
  pass    wake_latency_p99_ns  median 6.81 ms (worst 6.81 ms) vs baseline median 6.81 ms, limit 8.17 ms
  pass    lock_wait_max_ns     median 1.87 ms (worst 1.87 ms) vs baseline median 1.87 ms, limit 2.25 ms
  pass    mutex_wait_max_ns    median 1.84 ms (worst 1.84 ms) vs baseline median 1.84 ms, limit 2.21 ms
gate: PASS
```

### What the checks and exit codes mean

* `no_inversions` (with `--fail-on-inversion`) fails if any candidate trace has a priority inversion.
* `waits_resolved` fails if some mutex wait could not be judged either way, so a gap in the trace cannot hide an inversion.
* Each metric check passes while the median over the candidate traces stays within `--max-regress` (default 20%) of the baseline median. That is where the limits above come from, for example 1.58 ms times 1.2 is about 1.90 ms.

| Exit code | Meaning |
|-----------|---------|
| 0 | every check passed |
| 1 | a regression or an inversion |
| 2 | usage error, or an unreadable or corrupt trace |

For example, a missing file exits 2:

```text
ichnos: error: nope.kev: cannot read: I/O error: No such file or directory (os error 2)
```

### A GitHub Actions job

This job installs ichnos and gates the committed fixed fixture. Save it as `.github/workflows/ichnos-gate.yml`:

```yaml
name: ichnos gate

on:
  push:
  pull_request:

jobs:
  gate:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: actions-rust-lang/setup-rust-toolchain@v1
        with:
          toolchain: stable
      - run: cargo install --path crates/ichnos-cli
      - run: ichnos baseline fixtures/inversion-fixed.kev -o baseline.json
      - run: ichnos gate fixtures/inversion-fixed.kev --baseline baseline.json --fail-on-inversion --junit ichnos-gate.xml
```

Change the candidate in the last line to `fixtures/inversion-bad.kev` and the job fails. On GitHub Actions (`GITHUB_ACTIONS=true`), each failed check is also printed as an error annotation, so it shows up on the run summary:

```text
::error title=ichnos gate%3A no_inversions::1 of 1 run(s) have priority inversions; worst 25.01 ms: waiter tid 4 prio 30 blocked on mutex 0x1ecbaf8af0 held by tid 2 prio 10 while tid 3 prio 20 ran
```

In a real project, commit a `baseline.json` built from several known-good captures, and gate the traces your hardware-in-the-loop or QEMU job records for each change. The `ichnos-gate.xml` file plugs into any CI system that reads JUnit reports.

## Recap and next steps
Duration: 03:00

You:

* built a QNX program that causes a priority inversion with a `PTHREAD_PRIO_NONE` mutex,
* recorded it on a QEMU aarch64 target with `tracelogger -w`,
* found the high thread blocked in `THMUTEX` while the medium thread ran, first in `traceprinter` output and then with `ichnos report` and `ichnos inversions`,
* fixed it with `PTHREAD_PRIO_INHERIT` and saw 0 inversions and 40 owner boosts from priority 10 to 30,
* gated CI with `ichnos baseline` and `ichnos gate --fail-on-inversion --junit`.

### Next steps

* Record your own application with `tracelogger -w` and run `ichnos report --all` on it.
* Add `TraceEvent()` markers around your control loop so ichnos can report wake latency, response time and deadline misses for it.
* Record several runs with `qnx/capture/capture.sh --runs 20` and pass them all to `ichnos baseline` for a steadier baseline.

### Further reading

In the QNX SDP 8.0 documentation at [qnx.com/developers/docs/8.0](https://www.qnx.com/developers/docs/8.0/), look for these pages:

* "Detecting priority inversion" in the System Analysis Toolkit (SAT) user's guide.
* The `tracelogger` and `traceprinter` entries in the Utilities Reference.
* `pthread_mutexattr_setprotocol()` in the C Library Reference, for the mutex protocols.
* `mkqnximage` in the Utilities Reference, for building QEMU target images.

<!-- TODO(author): add direct links to the pages above once you have checked the URLs. -->
