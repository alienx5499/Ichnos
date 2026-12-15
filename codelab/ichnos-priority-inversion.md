id: ichnos-priority-inversion
title: Find a priority inversion on QNX with tracelogger and ichnos
summary: Record a QNX 8.0 trace with tracelogger, find mutex and message-passing priority inversions in it with ichnos, fix them with priority inheritance and stop them from coming back in CI
categories: Debugging & Tracing
tags: intermediate
platforms: QEMU
published: 2026-12-08
status: published
authors: Prabal Patra
feedback_link: https://github.com/alienx5499/Ichnos/issues

# Find a priority inversion on QNX with tracelogger and ichnos

## Welcome
Duration: 3:00

I tested `ichnos` on 877 real QNX 8.0 captures in QEMU: 770 demo runs (462 of 462 broken caught, 0 false alarms in 308 fixed) plus 107 stock QNX traces under network, disk and CPU load (0 flagged). Testing on stock software also found and fixed 3 real bugs in `ichnos`.

In this codelab you run a small QNX program that causes a priority inversion on purpose and record it with `tracelogger`. You then find the inversion twice. First you read the raw trace with `traceprinter`. Then you run `ichnos`, a host tool I wrote, which names the mutex, the owner, the waiter and the medium-priority thread that ran.

After that you fix the program with priority inheritance and check the fix in a second trace. Two optional steps go further: step 8 repeats the exercise for an inversion through QNX message passing, and step 9 adds a CI gate that fails the build if an inversion comes back.

The whole codelab takes about 87 minutes. Steps 8 and 9 take 20 of those, so without them it is about 67 minutes.

### What priority inversion is

![A messenger with a flag waits at a one-lane bridge while an ox caravan blocks the traveller on it](img/problem.png)

Three threads share one CPU. A low-priority thread takes a mutex. A high-priority thread wakes up and needs the same mutex, so it blocks and waits for the low thread to release it. Before the low thread can finish, a medium-priority thread becomes ready. It does not need the mutex, but it outranks the low thread, so it runs. Now the high thread is waiting on the medium thread, which it should always beat. That is a priority inversion, and it lasts as long as the medium thread keeps the CPU.

### What you'll learn

* How the demo program sets up a priority inversion and how to record it with `tracelogger -w` on QEMU.
* How to spot the inversion by hand in `traceprinter` output.
* How to let `ichnos` find, measure and list every inversion in a `.kev` trace.
* How `PTHREAD_PRIO_INHERIT` fixes mutex inversion, and what the priority boost looks like in the trace.
* Optional: how message passing on a `_NTO_CHF_FIXED_PRIORITY` channel causes the same inversion, and how to gate CI with `ichnos baseline` and `ichnos gate`.

### What you'll need

* **No-install path (steps 5 to 9 in your browser):** open the [ichnos playground](https://ichnos.0xprabal.com). It runs the same reader and analysis compiled to WebAssembly in your browser, with the five demo captures ready to click.
* **Local CLI path (steps 5 to 9):** a stable Rust toolchain (or a prebuilt binary from [Releases](https://github.com/alienx5499/Ichnos/releases)) and a clone of the repository. Steps 5 to 9 use the five captures committed in `fixtures/`, so they need no QNX installation.
* **Full capture path (steps 2 to 4):** QNX SDP 8.0 (a free non-commercial licence is available from myQNX; see [How to get a Free Non-commercial QNX License](https://qnx.github.io/codelabs/get-non-commercial-qnx-license/)), Docker, and `qemu-system-aarch64` on your host.

> aside positive
>
> If you only want to see the analysis, skip to step 5 or open the [playground](https://ichnos.0xprabal.com). The committed fixtures are real captures from the setup in steps 2 to 4.

---

## Set up the environment
Duration: 15:00

The capture setup has two halves: the QNX SDP runs inside a Linux container, and QEMU runs on your host. Allow 15 minutes for this step plus the time the SDP download takes. If you have never run QNX on QEMU, QNX's beginner codelab [How to setup and run the Quick Start Target Image (QSTI) on QEMU using Ubuntu](https://qnx.github.io/codelabs/setup-qsti-qemu-on-ubuntu/) is a good first stop.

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

On a Linux host you can skip the Mac setup above. The QNX SDP 8.0 host tools support Linux and Windows hosts, not macOS, so on Linux you can install the SDP directly and run the SDP commands in this codelab in your own shell instead of through `docker exec`. The capture script in step 4 is the exception: it always runs its build steps through `docker exec`, in the container named by `QNX_CONTAINER`. To use it, you still need a container that matches the list below. I have only run it with the docker-mac container on a Mac.

The repository's capture script expects:

* a running container named `qnx-build` (override with `QNX_CONTAINER`),
* your host `$HOME` mounted at `/home/$USER` inside the container,
* the SDP environment script at `~/qnx800/qnxsdp-env.sh` inside the container.

Check that the container is up and the SDP tools are on the path:

```sh
docker exec -it qnx-build bash
source ~/qnx800/qnxsdp-env.sh
```

### Add the QEMU target packages

The target image needs the QEMU virt board support and the virtio startup driver. Install these packages with the QNX Software Center:

* `com.qnx.qnx800.target.qemuvirt`
* `com.qnx.qnx800.target.driver.virtio.startup`
* `com.qnx.qnx800.quickstart.qemu`

The command-line Software Center inside the container needs your myQNX login. Read the email and password into shell variables first, so the password is never typed into the command itself:

```sh
read -r -p 'myQNX email: ' MYQNX_USER
read -r -s -p 'myQNX password: ' MYQNX_PASSWORD; echo
qnxsoftwarecenter_clt -myqnx.user "$MYQNX_USER" -myqnx.password "$MYQNX_PASSWORD" \
  -destination ~/qnx800 \
  -installPackage com.qnx.qnx800.target.qemuvirt,com.qnx.qnx800.target.driver.virtio.startup,com.qnx.qnx800.quickstart.qemu
unset MYQNX_PASSWORD
```

> aside negative
>
> If you type your myQNX password straight into the `qnxsoftwarecenter_clt` command, it ends up in your shell history (`~/.bash_history` in the container). Use the `read -s` lines above, or delete the line from your history afterwards.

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

From the same directory, on the host, boot the image with QEMU. This is the command `qnx/capture/capture.sh` uses, with the disk format spelled out: an aarch64 `virt` machine with two Cortex-A710 cores and 1 GB of RAM.

```sh
qemu-system-aarch64 -machine virt-8.2 -cpu cortex-a710 -smp 2 -m 1G \
    -drive file=output/disk-qemu.vmdk,format=vmdk,if=none,id=drv0 -device virtio-blk-device,drive=drv0 \
    -netdev user,id=net0 -device virtio-net-device,netdev=net0 \
    -object rng-random,filename=/dev/urandom,id=rng0 -device virtio-rng-device,rng=rng0 \
    -kernel output/ifs.bin -nographic
```

`format=vmdk` stops QEMU from guessing the disk format and opening it as raw. Keep the disk device before the network device, and keep the rng device: other QNX users on Apple Silicon report that the image finds no disk when the order is swapped, and that `sshd` does not start without a random source.

The QNX console appears in your terminal. Quit QEMU with `Ctrl+A`, then `X`.

---

## Build and run the demo workload
Duration: 12:00

The demo program lives in `qnx/workload/src/`. It is about 400 lines of C++20, headers included, that use native QNX calls directly.

### The three threads

| Thread | Priority | Does |
|--------|----------|------|
| low    | 10 | takes the shared mutex, spins 2 ms while holding it, rests 3 ms |
| medium | 20 | rests 15 ms, then burns CPU for 25 ms; never touches the mutex |
| high   | 30 | control loop: a `TimerCreate` pulse every 10 ms (`MsgReceivePulse` on a `ChannelCreate` channel), takes the mutex, works 200 us, releases it |

All three are `SCHED_FIFO` threads. Each one pins itself to CPU 0, so they compete for one core even on a two-core target:

```cpp
void pin_to_cpu0() {
    if (ThreadCtl(_NTO_TCTL_RUNMASK, reinterpret_cast<void *>(0x1)) == -1) die("ThreadCtl(RUNMASK)", errno);
}
```

The high thread has a 5 ms deadline, counted from the moment it wakes. Each run lasts 3 s, which is 300 loops.

### Bad mode and fixed mode

The only difference between the two modes is the mutex protocol:

```cpp
return lock_t{std::in_place_type<mutex_s>, opts.fixed ? PTHREAD_PRIO_INHERIT : PTHREAD_PRIO_NONE};
```

and the mutex wrapper in `qnx.hpp` sets it explicitly:

```cpp
// Mutex with an explicit protocol. QNX defaults to PTHREAD_PRIO_INHERIT, so the
// "bad" mode must ask for PTHREAD_PRIO_NONE on purpose.
class mutex_s {
   public:
    explicit mutex_s(int protocol) {
        pthread_mutexattr_t attr;
        if (int err = pthread_mutexattr_init(&attr)) {
            die("pthread_mutexattr_init", err);
        }
        if (int err = pthread_mutexattr_setprotocol(&attr, protocol)) {
            die("pthread_mutexattr_setprotocol", err);
        }
        if (int err = pthread_mutex_init(&mutex_, &attr)) {
            die("pthread_mutex_init", err);
        }
        (void)pthread_mutexattr_destroy(&attr);
    }
```

* With `PTHREAD_PRIO_NONE` (`--mode bad`), the low thread keeps priority 10 while it holds the mutex. When medium preempts it, high waits out the rest of medium's 25 ms burst.
* With `PTHREAD_PRIO_INHERIT` (`--mode fixed`), the kernel raises the low thread to the priority of the highest thread blocked on the mutex (30) until it unlocks. Medium cannot preempt it, so high waits only for low's 2 ms critical section.

> aside negative
>
> QNX mutexes already default to `PTHREAD_PRIO_INHERIT`. The bad mode has to ask for `PTHREAD_PRIO_NONE` on purpose. In real code, inversions like this usually come from a mutex attribute someone set explicitly, or from a lock that is not a mutex at all, such as a semaphore or a spin on a flag, where the kernel cannot know who the owner is.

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
source ~/qnx800/qnxsdp-env.sh
make -C qnx/workload
```

The build uses QNX recursive make: `qnx/workload/common.mk` adds `-std=c++20 -D_QNX_SOURCE -D_FORTIFY_SOURCE=2 -O2 -Wall -Wextra -Wshadow -Werror` to `qcc -Vgcc_ntoaarch64 -EL`, and the binary lands in `qnx/workload/nto/aarch64/le/ichnos-demo`.

### Put it on the target

`mkqnximage` picks up extra files from `local/snippets/` in its working directory. Create `local/snippets/data_files.custom` there with one line that copies the binary to `/data` (use the path to your clone as the container sees it):

```text
[perms=0755] ichnos-demo=/home/<you>/path/to/ichnos/qnx/workload/nto/aarch64/le/ichnos-demo
```

Rebuild the image with the same `mkqnximage` command as in step 2 and boot it again.

### Run both modes

At the target shell:

```sh
/data/ichnos-demo --mode bad
/data/ichnos-demo --mode fixed
```

Each run prints its start line and, after 3 s, a summary. You should see output similar to the following. These are the summary lines from the runs behind the committed fixtures:

```text
ichnos-demo mode=bad loops=300 misses=16 max_wake_us=16708 max_lock_wait_us=25057 max_response_us=25271
ichnos-demo mode=fixed loops=300 misses=0 max_wake_us=6997 max_lock_wait_us=1871 max_response_us=2081
```

Bad mode missed 16 deadlines and the high thread once waited 25 ms for the lock. Fixed mode missed none. The summary line has no way to say why bad mode misses, so in the next step you record a trace of each run.

---

## Record traces with tracelogger
Duration: 8:00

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

The script also gzips each trace before `base64`, because a busy trace can be tens of megabytes and the serial console is the slowest step. If you do the same, add `| gunzip` after `base64 --decode`.


### Or let the script do steps 3 and 4

`qnx/capture/capture.sh` does all of this in one go: it builds the workload in the container, writes `data_files.custom` and a `post_start.custom` snippet that runs all five demo modes under `tracelogger -w -n 0 -s 8` at boot, builds the image, boots QEMU, decodes the traces into `fixtures/`, and checks each one with the host `traceprinter`. `-n 0` lifts the buffer cap and 8 s outlasts the run, so the run-end marker is always in the trace. The committed bad, fixed and semaphore fixtures come from an earlier version of the script that used `tracelogger -w -s 6`, the command shown above; the header of each `fixtures/*.traceprinter.txt` shows which one recorded it.

```sh
qnx/capture/capture.sh
```

With `--runs 20` it records 20 runs of each mode in one boot into `qnx/capture/out/` and prints the spread of the summary numbers, without touching the fixtures.

### Optional: record stock QNX under load

A clean result on my own demo says little about false alarms on software I did not write. A case named `stock-<load>` leaves the demo out of the image and records only programs that ship in it, for about 5 seconds each, inside the same 8 second `tracelogger -w` capture:

| Case | What runs |
| --- | --- |
| `stock-net` | `iperf3` client and server over loopback (2 streams) and `ping -f 127.0.0.1`, all through `io-sock` |
| `stock-disk` | `head`, `cp`, `tar` and `sync` on 1 MB files in `/tmp`, and `find` over `/system`, `/data` and `/proc/boot`, all through `devb-virtio` |
| `stock-cpu` | four loops at once that pipe 256 KB of `/dev/urandom` through `gzip -9`, `gunzip`, `sort` and `sha1sum` |
| `stock-mixed` | all three at once, with the `iperf3` client at priority 30 (`on -p 30`) |

These traces stay in `/dev/shmem` so the disk load does not fill or feed them. From the repository root:

```sh
cd qnx/capture
CASES="stock-net stock-disk stock-cpu stock-mixed" RUNS=13 BATCH=13 \
    RESULTS=$PWD/out/stock ./matrix.sh
cargo run --release -p kev-score -- out/stock
```

`kev-score` analyses every process of each trace, because no trace has a run marker, and counts any inversion, message-passing inversion or semaphore stall as a false alarm. It writes one row per trace to `out/stock/results.csv`. On my 107 captures it printed `caught 0 of 0 broken runs; 0 false alarms in 107 fixed runs`: no inversion of any kind on stock QNX under these loads ("fixed runs" here means runs with nothing to catch). The README's results section has the numbers and the three ichnos bugs these captures exposed. The traces are large (about 30 to 100 MB each), so allow about two hours on a laptop.

---

## Read the raw trace with traceprinter
Duration: 10:00

`traceprinter` is the SDP host tool that turns a `.kev` file into text. Inside the container:

```sh
traceprinter -f fixtures/inversion-bad.kev
```

The repository keeps that output in `fixtures/inversion-bad.traceprinter.txt`. You should see output similar to the following at the top. The header confirms how the trace was recorded:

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

You should see output similar to the following (trimmed to the first five hits):

```text
15353:t:0x300780ed CPU:00 THREAD          :THMUTEX            pid:569362 tid:4 priority:30 policy:1
16504:t:0x30aa0b47 CPU:00 THREAD          :THMUTEX            pid:569362 tid:4 priority:30 policy:1
16968:t:0x30e2ca22 CPU:00 THREAD          :THMUTEX            pid:569362 tid:4 priority:30 policy:1
17186:t:0x30f5c34f CPU:00 THREAD          :THMUTEX            pid:569362 tid:4 priority:30 policy:1
17474:t:0x31113c83 CPU:00 THREAD          :THMUTEX            pid:569362 tid:4 priority:30 policy:1
```

Here is the first hit (line 15353) with the events just before and after it:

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

So the low thread holds the mutex, the high thread waits for it, and the medium thread has the CPU: a priority inversion. To measure how long it lasted, you would scroll forward until tid 4 runs again, convert the cycle counter (`TRACE_CYCLES_PER_SEC:: 62500000`) to time, and then do the same for every other `THMUTEX` hit. `ichnos` does this for all of them.

---

## Let ichnos find it
Duration: 8:00

`ichnos` parses the `.kev` file directly, so it runs anywhere Rust does and needs no SDP. Install it from crates.io:

```sh
cargo install --locked ichnos-cli
```

To build your checkout instead, run `cargo install --locked --path crates/ichnos-cli` from the repository root.

> aside positive
>
> To skip the Rust build, download a prebuilt binary from the repository's [Releases page](https://github.com/alienx5499/Ichnos/releases). There is one archive per platform with a `SHA256SUMS` file, and `docs/install.md` in the repository shows how to check and install it.

You can also run it without installing, with `cargo run -q -p ichnos-cli -- <args>`. The outputs below come from that.

### The report

```sh
ichnos report fixtures/inversion-bad.kev
```

You should see output similar to the following:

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

Here is how to read it, from the top:

* The `process` line names the process that wrote the run-start marker (code 1), which is the one ichnos picked. Use `--pid N` or `--all` to choose another.
* The `Priority inversions` table tells the story you found by hand, for all 16 episodes. Each row has the mutex, the owner, the waiter, the medium thread that ran, and how long it lasted. The first row, at 1.079 s, is the excerpt from step 5.
* `Priority inheritance boosts: 0` means the kernel never raised the owner's priority, so the mutex protocol is the first thing to check.
* The `Marker latency` table comes from the program's own markers. It shows 16 deadline misses, the same count as the inversions, and a p99 response of 23.72 ms against a 5 ms deadline.
* The `Worst sync waits` table shows the high thread blocked on this mutex 37 times. Only 16 of those were inversions; in the other 21, no medium thread ran while the high thread waited.

### One line per inversion

```sh
ichnos inversions fixtures/inversion-bad.kev
```

You should see output similar to the following:

```text
at 1.079 s for 20.42 ms: mutex 0x1ecbaf8af0, owner tid 2 prio 10, waiter tid 4 prio 30, medium tid 3 prio 20 on cpu 0
at 1.249 s for 15.26 ms: mutex 0x1ecbaf8af0, owner tid 2 prio 10, waiter tid 4 prio 30, medium tid 3 prio 20 on cpu 0
at 1.329 s for 20.42 ms: mutex 0x1ecbaf8af0, owner tid 2 prio 10, waiter tid 4 prio 30, medium tid 3 prio 20 on cpu 0
...
at 4.020 s for 14.69 ms: mutex 0x1ecbaf8af0, owner tid 2 prio 10, waiter tid 4 prio 30, medium tid 3 prio 20 on cpu 0
```

The `...` line stands for 12 more lines of the same form, cut here for space.

This form is easy to `grep` or count. Add `--min-inversion 100us` to hide short episodes.

### Other formats

`ichnos report --format md` prints the same report as Markdown, ready for a pull request comment. `--format json` prints every field, including the rows the text report shortens.

> aside negative
>
> The fixture timings come from QEMU software emulation on a Mac, not real hardware. The timer pulse alone jitters by several milliseconds. Compare bad against fixed from the same setup, and do not read any number here as a hardware latency.

---

## Fix it with priority inheritance
Duration: 6:00

![The traveller on the bridge walks on stilts as tall as the messenger, so the caravan no longer blocks him](img/fixed.png)

The fix is one argument: create the mutex with `PTHREAD_PRIO_INHERIT`, which is also the QNX default. In the demo that is `--mode fixed`. In your own code, either remove the `pthread_mutexattr_setprotocol(&attr, PTHREAD_PRIO_NONE)` call or set `PTHREAD_PRIO_INHERIT` explicitly.

Now run ichnos on the fixed trace:

```sh
ichnos report fixtures/inversion-fixed.kev
```

You should see output similar to the following:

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
  kind       waits  worst    object        waiter         owner          at
  mutex      40     1.84 ms  0x48cac41c40  tid 4 prio 30  tid 2 prio 10  2.524 s
  semaphore  0      -        -             -              -              -
```

The first `...` stands for 16 more boost rows of the same form, cut here for space; the `... 20 more` line is printed by ichnos.

The fixed trace has no inversions and no deadline misses. It has 40 boosts: every time the high thread blocked on the mutex (40 waits), the kernel raised the owner, tid 2, from priority 10 to 30. The worst mutex wait dropped from 25.03 ms to 1.84 ms, close to the low thread's 2 ms critical section.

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

The high thread blocks, and this time tid 2 runs next, at priority 30, ahead of the medium thread. The low thread finishes its critical section (marker 22, role 0 = low) and unlocks. The high thread becomes ready, and tid 2 drops back to priority 10.

Here are both runs in `ichnos tui`. On top, the timeline of the first inversion in `inversion-bad.kev`: the high thread waits 20.42 ms on the mutex while the medium thread runs and the low owner sits ready. Below, the Gate tab for `inversion-fixed.kev` compared against the bad run: every check passes, with 0 inversions.

![ichnos timeline of a 20.42 ms inversion above the gate for the fixed trace, which passes with 0 inversions](img/timeline-bad-vs-fixed.png)

---

## Priority inversion through message passing
Duration: 10:00

This step is optional. You can skip to step 10 and come back to it later.

![A messenger holds out a letter to a ferryman who cannot reach his winch because grazing oxen stand in the way, while a traveller hangs stalled on the ferry mid-gorge](img/ipc.png)

A high-priority thread can also end up waiting on a low-priority one without any mutex. On QNX, most services are servers: a client calls `MsgSend()` and stays blocked until the server calls `MsgReply()`. If the server runs at a low priority, a medium-priority thread can preempt it while the client waits, which is the same inversion as before with a channel in place of the mutex.

QNX handles this with priority inheritance over message passing. By default, a server thread that receives a message runs at the priority of the client that sent it. A channel created with `_NTO_CHF_FIXED_PRIORITY` turns that off, and the [`ChannelCreate()` reference](https://www.qnx.com/developers/docs/8.0/com.qnx.doc.neutrino.lib_ref/topic/c/channelcreate.html) describes the flag as "Suppress priority inheritance when receiving messages." The [Priority inversion](https://www.qnx.com/developers/docs/8.0/com.qnx.doc.neutrino.getting_started/topic/s1_msg_prio_interitance.html) section of "Getting Started with the QNX OS" explains the mechanism in more depth.

### The message-passing variant

With `--lock ipc`, the demo turns the low thread (priority 10) into a server on its own channel: `MsgReceive`, spin 2 ms, `MsgReply`. The high thread does one `MsgSend` per period where it took the mutex before. The medium thread bursts as before. `--mode` picks the channel flags, in `qnx/workload/src/ipc.hpp` (`channel_s` in `qnx.hpp` passes them to `ChannelCreate()`):

```cpp
    explicit ipc_server_s(bool fixed_priority) : channel_(fixed_priority ? _NTO_CHF_FIXED_PRIORITY : 0) {}
```

* `--mode bad` creates the channel with `_NTO_CHF_FIXED_PRIORITY`. The server picks up high's message at priority 10, medium preempts it, and high waits in `REPLY` for the rest of medium's burst.
* `--mode fixed` creates it with no flags. The server picks up the message at priority 30, runs ahead of medium and replies within about 2 ms.

### Run and record it

At the target shell, record each mode the way the capture script does:

```sh
tracelogger -w -n 0 -s 8 -f /tmp/ipc-bad.kev &
sleep 1
/data/ichnos-demo --lock ipc --mode bad
wait
```

Repeat with `/tmp/ipc-fixed.kev` and `--mode fixed`. `-n 0` lifts tracelogger's buffer cap and `-s 8` outlasts the run, so the run-end marker is always in the trace. To let the script record only these two traces into `fixtures/`, leaving the others alone:

```sh
CAPTURE_TAGS="ipc-bad ipc-fixed" qnx/capture/capture.sh
```

These are the summary lines from the runs behind the committed fixtures, as recorded in their run-end markers:

```text
ichnos-demo lock=ipc loops=299 misses=72 max_wake_us=20742 max_lock_wait_us=27124 max_response_us=27340
ichnos-demo lock=ipc loops=300 misses=0 max_wake_us=4221 max_lock_wait_us=2098 max_response_us=2338
```

### The inversion in the raw trace

In `fixtures/inversion-ipc-bad.traceprinter.txt`, the high thread (tid 4) sends its request for loop 2 on connection `0x40000001`:

```text
t:0x2fc84379 CPU:00 USREVENT        :EVENT:20          , d0:0x00000002 d1:0x00000002
t:0x2fc844b1 CPU:00 KER_CALL        :MSG_SENDV/11
                      coid:0x40000001
                    sparts:1
                    rparts:0
                    msg[0]:"" (0x00000000 0x00000000 0x00000000)
t:0x2fc8456d CPU:00 COMM            :SND_MESSAGE        rcvid:0x00030001 pid:573458
t:0x2fc845ea CPU:00 THREAD          :THREADY            pid:573458 tid:2 priority:10 policy:1
t:0x2fc84628 CPU:00 THREAD          :THREPLY            pid:573458 tid:4 priority:30 policy:1
t:0x2fc84667 CPU:00 THREAD          :THRUNNING          pid:573458 tid:3 priority:20 policy:1
...
t:0x2fdb5781 CPU:00 THREAD          :THNANOSLEEP        pid:573458 tid:3 priority:20 policy:1
t:0x2fdb57c0 CPU:00 THREAD          :THRUNNING          pid:573458 tid:2 priority:10 policy:1
t:0x2fdb58f8 CPU:00 COMM            :REC_MESSAGE        rcvid:0x00030001 pid:573458
```

The server, tid 2, becomes ready at priority 10, not 30. The high thread blocks in `REPLY`, and the medium thread, tid 3, gets the CPU. Only when medium goes back to sleep does the server run and receive the message. From `0x2fc84667` to `0x2fdb57c0` is 1,249,625 cycles, which is 19.99 ms at 62,500,000 cycles per second.

### Let ichnos find it

```sh
ichnos report fixtures/inversion-ipc-bad.kev
```

You should see output similar to the following:

```text
ichnos report: fixtures/inversion-ipc-bad.kev
  trace: QNX 8.0.0 QEMU_virt, 2 CPU(s), 27023 events over 8.001 s
  process: pid 573458 (data/ichnos-demo)
  run: ichnos-demo lock=ipc period_us=10000 deadline_us=5000 mode=bad

Priority inversions: 0

Priority inheritance boosts: 0

Message-passing inversions: 74, worst 25.05 ms, total 1.567 s
  chid  coid        server         client         medium (ran)   start    duration
  0x1   0x40000001  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  1.039 s  19.99 ms
  0x1   0x40000001  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  1.079 s  22.42 ms
  0x1   0x40000001  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  1.119 s  25.03 ms
  0x1   0x40000001  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  1.169 s  16.20 ms
  0x1   0x40000001  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  1.201 s  25.02 ms
  ...
  0x1   0x40000001  tid 2 prio 10  tid 4 prio 30  tid 3 prio 20  1.829 s  22.47 ms
  ... 54 more (see --format json)
  the server kept its own priority while the client waited on it (a channel made with _NTO_CHF_FIXED_PRIORITY); a default channel lets it run at the client's

Marker latency: 299 loops, 72 deadline misses
  metric        count  p50      p90       p99       max
  wake latency  299    3.73 ms  17.69 ms  20.17 ms  20.74 ms
  response      299    2.23 ms  26.53 ms  27.31 ms  27.34 ms
  lock wait     299    2.03 ms  26.31 ms  27.10 ms  27.13 ms

Worst sync waits
  kind       waits  worst  object  waiter  owner  at
  mutex      0      -      -       -       -      -
  semaphore  0      -      -       -       -      -
```

I trimmed 14 of the 20 table rows that ichnos prints; the first row is the excerpt above.

* The `Message-passing inversions` table has 74 rows. Each names the channel (`chid`), the client's connection (`coid`), the server, the client and the thread that ran in between. The demo's server passes no info buffer to `MsgReceive`, so ichnos finds the server from the thread that leaves `RECEIVE` during the client's `MSG_SENDV` on the same CPU.
* 71 of the 74 are medium's bursts, worst 25.05 ms. The other 3 are pieces under 0.2 ms where priority 21 threads of other processes ran.
* The run missed 72 deadlines out of 299 loops, with a p99 response of 27.31 ms against the 5 ms deadline.

`ichnos inversions` lists message-passing inversions too, one line each, with an `ipc:` prefix:

```sh
ichnos inversions fixtures/inversion-ipc-bad.kev
```

You should see output similar to the following:

```text
ipc: at 1.039 s for 19.99 ms: message to chid 0x1 (coid 0x40000001), client tid 4 prio 30 waited on server tid 2 prio 10, medium tid 3 prio 20 on cpu 0
ipc: at 1.079 s for 22.42 ms: message to chid 0x1 (coid 0x40000001), client tid 4 prio 30 waited on server tid 2 prio 10, medium tid 3 prio 20 on cpu 0
ipc: at 1.119 s for 25.03 ms: message to chid 0x1 (coid 0x40000001), client tid 4 prio 30 waited on server tid 2 prio 10, medium tid 3 prio 20 on cpu 0
...
ipc: at 3.999 s for 18.72 ms: message to chid 0x1 (coid 0x40000001), client tid 4 prio 30 waited on server tid 2 prio 10, medium tid 3 prio 20 on cpu 0
```

I trimmed 70 of the 74 lines. Semaphore stalls get a `sem:` prefix the same way. A trace with mutex inversions only keeps the unprefixed lines shown in step 6.

### The fix

In your own servers, create the channel without `_NTO_CHF_FIXED_PRIORITY` unless you have a reason to pin the server's priority. In the demo that is `--mode fixed`:

```sh
ichnos report fixtures/inversion-ipc-fixed.kev
```

You should see output similar to the following:

```text
ichnos report: fixtures/inversion-ipc-fixed.kev
  trace: QNX 8.0.0 QEMU_virt, 2 CPU(s), 25603 events over 8.001 s
  process: pid 614418 (data/ichnos-demo)
  run: ichnos-demo lock=ipc period_us=10000 deadline_us=5000 mode=fixed 

Priority inversions: 0

Priority inheritance boosts: 0

Message-passing boosts: 1
  chid  server               for client     at
  0x1   tid 2 prio 10 -> 30  tid 4 prio 30  1.027 s

Marker latency: 300 loops, 0 deadline misses
  metric        count  p50      p90      p99      max
  wake latency  300    2.80 ms  3.71 ms  4.16 ms  4.22 ms
  response      300    2.24 ms  2.26 ms  2.30 ms  2.34 ms
  lock wait     300    2.03 ms  2.04 ms  2.07 ms  2.11 ms

Worst sync waits
  kind       waits  worst  object  waiter  owner  at
  mutex      0      -      -       -       -      -
  semaphore  0      -      -       -       -      -
```

The fixed run has no message-passing inversions and no deadline misses. There is only one boost, from priority 10 to 30 on the first message, because QNX leaves the server at the inherited priority while it waits in `RECEIVE` again, so later messages find it at 30 already.

### Gate it

With `--fail-on-inversion`, `ichnos gate` adds a `no_ipc_inversions` check to any run that has message waits. Step 9 explains the gate in full. Against a baseline from the fixed trace, the bad trace fails that check:

```sh
ichnos baseline fixtures/inversion-ipc-fixed.kev -o ipc-baseline.json
ichnos gate fixtures/inversion-ipc-bad.kev --baseline ipc-baseline.json --fail-on-inversion
```

You should see output similar to the following:

```text
ichnos: baseline of 1 trace(s) written to ipc-baseline.json
ichnos gate: 1 candidate trace(s)
  result  check                detail
  pass    no_inversions        no priority inversion in 1 run(s)
  pass    waits_resolved       every mutex wait judged in 1 run(s)
  FAIL    no_ipc_inversions    1 of 1 run(s) have message-passing inversions; worst 25.05 ms: client tid 4 prio 30 waited on server tid 2 prio 10 on channel 1 while tid 3 prio 20 ran; a channel without _NTO_CHF_FIXED_PRIORITY lets the server inherit
  pass    inversions           median 0 (worst 0) vs baseline median 0, limit 0
  pass    inversion_max_ns     median 0 ns (worst 0 ns) vs baseline median 0 ns, limit 0 ns
  FAIL    deadline_misses      median 72 (worst 72) vs baseline median 0, limit 0
  FAIL    response_p99_ns      median 27.31 ms (worst 27.31 ms) vs baseline median 2.30 ms, limit 2.76 ms
  FAIL    response_max_ns      median 27.34 ms (worst 27.34 ms) vs baseline median 2.34 ms, limit 2.81 ms
  FAIL    wake_latency_p99_ns  median 20.17 ms (worst 20.17 ms) vs baseline median 4.16 ms, limit 4.99 ms
  FAIL    lock_wait_max_ns     median 27.13 ms (worst 27.13 ms) vs baseline median 2.11 ms, limit 2.53 ms
  skip    mutex_wait_max_ns    not in the baseline
gate: FAIL, 6 of 11 checks failed
```

`mutex_wait_max_ns` is skipped because the message-passing runs take no mutex, so the baseline has no value for it. Gating `fixtures/inversion-ipc-fixed.kev` against the same baseline passes, with `pass    no_ipc_inversions    no message-passing inversion in 1 run(s)`.

---

## Stop the regression in CI
Duration: 10:00

This step is optional. You can skip to step 10 and come back to it later.

![An orange barrier lowered in front of the bridge stops an ox caravan while the messenger crosses freely](img/gate.png)

If someone later sets `PTHREAD_PRIO_NONE` again, nothing in the build notices. `ichnos gate` compares candidate traces against a baseline from known-good traces and exits non-zero on a regression.

### Record a baseline

```sh
ichnos baseline fixtures/inversion-fixed.kev -o baseline.json
```

You should see output similar to the following:

```text
ichnos: baseline of 1 trace(s) written to baseline.json
```

The baseline keeps the median and worst value of each metric. Pass several traces to smooth out run-to-run noise.

### Gate a trace

Gate the bad trace against that baseline, failing on any inversion and writing a JUnit report:

```sh
ichnos gate fixtures/inversion-bad.kev --baseline baseline.json --fail-on-inversion --junit ichnos-gate.xml
```

You should see output similar to the following:

```text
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

The exit code is 1. The fixed trace against the same baseline passes:

```sh
ichnos gate fixtures/inversion-fixed.kev --baseline baseline.json --fail-on-inversion --junit ichnos-gate.xml
```

You should see output similar to the following:

```text
ichnos gate: 1 candidate trace(s)
  result  check                detail
  pass    no_inversions        no priority inversion in 1 run(s)
  pass    waits_resolved       every mutex wait judged in 1 run(s)
  pass    inversions           median 0 (worst 0) vs baseline median 0, limit 0
  pass    inversion_max_ns     median 0 ns (worst 0 ns) vs baseline median 0 ns, limit 0 ns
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
* `waits_resolved` fails if a mutex wait has no thread priorities (a trace recorded without `-w`), so a gap in the trace cannot hide an inversion. Waits that no capture mode could settle, such as a lock call that read no owner because the owner was releasing the mutex, are counted by cause in the same line and do not fail it.
* `no_ipc_inversions` (with `--fail-on-inversion`, for runs with message waits) fails if a client waited on a server running below its priority while another thread ran, as in step 8.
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
      - run: cargo install --locked ichnos-cli
      - run: ichnos baseline fixtures/inversion-fixed.kev -o baseline.json
      - run: ichnos gate fixtures/inversion-fixed.kev --baseline baseline.json --fail-on-inversion --junit ichnos-gate.xml
```

Change the candidate in the last line to `fixtures/inversion-bad.kev` and the job fails. On GitHub Actions (`GITHUB_ACTIONS=true`), each failed check is also printed as an error annotation, so it shows up on the run summary:

```text
::error title=ichnos gate%3A no_inversions::1 of 1 run(s) have priority inversions; worst 25.01 ms: waiter tid 4 prio 30 blocked on mutex 0x1ecbaf8af0 held by tid 2 prio 10 while tid 3 prio 20 ran
```

In a real project, commit a `baseline.json` built from several known-good captures, and gate the traces your hardware-in-the-loop or QEMU job records for each change. The `ichnos-gate.xml` file plugs into any CI system that reads JUnit reports.

---

## Troubleshooting
Duration: 2:00

| Symptom | Cause | Fix |
|---------|-------|-----|
| The docker-mac image fails to build | The Dockerfile's Ubuntu 20.04 base image | Change the base image to Ubuntu 22.04, as in step 2 |
| `qnxsoftwarecenter_clt` does not install the QEMU packages | It needs a valid myQNX login with an SDP 8.0 licence | Check the email and password you entered, and get the free non-commercial licence first |
| `capture: container qnx-build is not running` | The container is stopped, or has another name | Start it with `docker start qnx-build`, or set `QNX_CONTAINER` to your container's name |
| `capture: qemu-system-aarch64 not found on the host` | QEMU is missing on the host (it does not count if it is only in the container) | Install `qemu-system-aarch64` on the host |
| `capture: <path> is outside $HOME, so the container cannot see it` | The container mounts only your host `$HOME` | Clone the repository somewhere under `$HOME` |
| `capture: mkqnximage produced no ifs.bin (see .../mkqnximage.log)` | `mkqnximage` failed inside the container | Read `mkqnximage.log`, and check that the three QEMU target packages from step 2 are installed |
| `capture: timed out after 600s (see .../console.log)` | The run did not finish within `BOOT_TIMEOUT` seconds | Read `qnx/capture/vm/console.log`, or raise `BOOT_TIMEOUT` |
| A garbled `.kev` file when you decode a trace by hand | The QEMU console log has carriage returns in it | Strip them with `tr -d '\r'` first, as in step 4 |
| `capture: inversion-bad.kev failed verification` | The trace is too short, or is missing the run start or run end marker | Record with `-n 0` and an `-s` longer than the run (the script uses `-n 0 -s 8`) |
| Mounts fail with `Invalid argument` when you boot by hand | QEMU opened `disk-qemu.vmdk` as raw | Pass `format=vmdk` in the `-drive` option, as in step 2 |
| `make` or `q++` hangs with no output | `~/.qnx/license` is read-only inside the container | Run `chmod -R u+w ~/.qnx` in the container |
| `traceprinter` is not found at the target shell | It is not in the default target image | Copy the trace off the target and run the SDP host `traceprinter` in the container |
| The container runs an old copy of a script you just edited | Docker Desktop can serve a stale copy of an edited file in the shared home folder | Save the script under a new file name, or pipe it to `bash -s` over stdin as `capture.sh` does |
| `ichnos: error: nope.kev: cannot read: I/O error: No such file or directory (os error 2)`, exit code 2 | A usage error, or a missing, unreadable or corrupt trace | Check the path and the arguments |

---

## Clean up
Duration: 2:00

If you booted QEMU by hand, quit it with `Ctrl+A`, then `X`. Then stop the container on the host:

```sh
docker stop qnx-build
```

From the repository root, remove the files the steps wrote:

```sh
rm -f baseline.json ipc-baseline.json ichnos-gate.xml
rm -rf qnx/capture/vm qnx/capture/out
```

The last line removes the image and traces that `capture.sh` builds; git ignores both folders. `capture.sh` overwrites the committed fixtures, so if you ran it without `--runs`, `git checkout fixtures/` puts them back. To remove ichnos itself, run `cargo uninstall ichnos-cli`.

---

## Summary and next steps
Duration: 1:00

### What you achieved

* You built and ran a QNX program that triggers a priority inversion with a `PTHREAD_PRIO_NONE` mutex and recorded it on a QEMU aarch64 target with `tracelogger -w`.
* You found the high thread blocked in `THMUTEX` while the medium thread ran, first in `traceprinter` output and then with `ichnos report` and `ichnos inversions`.
* You reproduced 16 mutex priority inversions (worst 25.01 ms) and 16 deadline misses in `fixtures/inversion-bad.kev`, then verified the `PTHREAD_PRIO_INHERIT` fix in `fixtures/inversion-fixed.kev`: 0 inversions, 40 owner boosts from priority 10 to 30, and 0 deadline misses.
* If you did step 8, you reproduced 74 message-passing inversions (worst 25.05 ms) and 72 deadline misses on a `_NTO_CHF_FIXED_PRIORITY` channel, and saw them drop to 0 inversions, 1 boost and 0 misses on a default channel.
* If you did step 9, you gated CI with `ichnos baseline` and `ichnos gate --fail-on-inversion --junit`, seeing the bad trace fail 9 of 10 checks and the fixed trace pass.

### Next steps

* **Try your own traces in the playground:** open [ichnos.0xprabal.com](https://ichnos.0xprabal.com) and drop any `tracelogger -w` `.kev` file on the page. Everything runs locally in WebAssembly with nothing uploaded.
* **Gate your CI pipeline:** commit a `baseline.json` built from known-good runs (`qnx/capture/capture.sh --runs 20`) and run `ichnos gate --fail-on-inversion --junit` or use the repository's GitHub Action (`docs/github-action.md`).
* **Query traces over MCP:** connect your AI assistant to `ichnos mcp` (`docs/mcp.md`) to inspect inversions, boosts and loop latencies directly from `.kev` files.
* **Instrument your own control loop:** add `TraceEvent()` markers around your periodic loop so `ichnos` reports wake latency, response time and deadline misses alongside inversions.

### Further reading

From the QNX SDP 8.0 documentation:

* [Detecting priority inversion](https://www.qnx.com/developers/docs/8.0/com.qnx.doc.ide.userguide/topic/detecting_priority_inversion.html), in the QNX Momentics IDE User's Guide, for the same hunt with the System Profiler.
* [tracelogger](https://www.qnx.com/developers/docs/8.0/com.qnx.doc.neutrino.utilities/topic/t/tracelogger.html) and [traceprinter](https://www.qnx.com/developers/docs/8.0/com.qnx.doc.neutrino.utilities/topic/t/traceprinter.html) in the Utilities Reference.
* [pthread_mutexattr_setprotocol()](https://www.qnx.com/developers/docs/8.0/com.qnx.doc.neutrino.lib_ref/topic/p/pthread_mutexattr_setprotocol.html) in the C Library Reference, for the mutex protocols.
* [ChannelCreate()](https://www.qnx.com/developers/docs/8.0/com.qnx.doc.neutrino.lib_ref/topic/c/channelcreate.html) in the C Library Reference, for `_NTO_CHF_FIXED_PRIORITY`.
* [Priority inversion](https://www.qnx.com/developers/docs/8.0/com.qnx.doc.neutrino.getting_started/topic/s1_msg_prio_interitance.html) in "Getting Started with the QNX OS", for priority inheritance over message passing.
* [mkqnximage](https://www.qnx.com/developers/docs/8.0/com.qnx.doc.neutrino.utilities/topic/m/mkqnximage.html) in the Utilities Reference, for building QEMU target images.

### Share your work

Questions, bugs or ideas for ichnos: open an issue at [github.com/alienx5499/Ichnos/issues](https://github.com/alienx5499/Ichnos/issues). To talk about tracing on QNX, join the QNX community on [Discord](https://discord.gg/Jj4EkkrFTT) and [Reddit](https://www.reddit.com/r/qnx).
