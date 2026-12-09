# Real traces

The fixtures in the Quickstart come from a demo program I wrote to cause a priority inversion. I also wanted to know what ichnos finds on a QNX system that runs nothing of mine, so I ran it on two plain captures of a stock QNX 8.0 target and checked the results against `traceprinter`, the trace printer that ships with the QNX SDP.

## The traces

Both are captures I made with `tracelogger` on stock QNX 8.0.0 running in QEMU (`QEMU_virt`, aarch64, 2 CPUs, 62.5 MHz cycle counter, so one tick is 16 ns). No demo workload runs: only the system services the image starts and the shell script that started `tracelogger`.

| file | tracelogger command | mode | events | span |
|------|---------------------|------|--------|------|
| `boot.kev` (also `fixtures/boot.kev`) | `tracelogger -s 2 -f /tmp/t.kev` | normal | 44,430 | 2.005 s |
| `wide.kev` | `tracelogger -w -s 2 -f /tmp/w.kev` | wide | 45,095 | 2.008 s |

Each trace has 31 processes. The busy ones are `procnto-smp-instr` (pid 1), `io-sock` (pid 126988), `devb-virtio` (pid 28679), `tracelogger` itself, and short-lived `sh`, `mkdir`, `printf`, `cat`, `rm` and `chmod` processes from the capture script. Others present: `slogger2`, `devc-serpl011`, `ksh`, `fsevmgr`, `random`, `pipe`, `devc-pty`, `dumper`, `dhcpcd`, `qconn`, `mqueue`.

The difference that matters: in normal mode thread events carry no priority and `SYNC_MUTEX_LOCK` carries only the mutex address. In wide mode thread events carry the priority and the lock call carries the owner word. ichnos needs both to judge a wait for inversion.

## Commands

Neither trace has a run-start marker, so the default scope refuses with exit 2 and a hint; `--all` or `--pid` is needed.

```sh
cargo build --release -p ichnos-cli
ichnos report boot.kev --all
ichnos report wide.kev --all
ichnos report wide.kev --all --format json > wide.json
ichnos report wide.kev --pid 126988   # io-sock
ichnos report wide.kev --pid 28679    # devb-virtio
ichnos report wide.kev --pid 1        # procnto
ichnos inversions wide.kev --all
ichnos export wide.kev --all -o wide-chrome.json
traceprinter -f wide.kev > wide.txt   # inside the QNX SDP environment
```

The per-thread wakeup figures below come from the `threads[].wakeup` field of the JSON report; the text report does not show them.

## Findings

### Priority inversions: none

`ichnos inversions --all` prints nothing on either trace, and both reports say `Priority inversions: 0`.

On `wide.kev` this is a real negative result. ichnos saw 44 mutex waits:

- 25 `THMUTEX` waits. 19 of them are condvar requeues: a thread waiting on a condition variable is signalled while the mutex is held and moves onto the mutex. 18 are `io-sock` tid 20 (`pf purge`), 1 is tid 19 (`sctp_iterator`). The other 6 are ordinary contended locks that ichnos judged: `io-sock` tid 27 and tid 33, and `devb-virtio` tid 13 and tid 14 twice each. In every one of the 6 the waiter and the owner had the same priority (21 in `io-sock`, 10 in `devb-virtio`), so an inversion was not possible.
- 19 `THMUON_MUTEX` waits, all short (longest 23 us). These are not pthread mutexes; see "Bugs and gaps" below.

On `boot.kev` the zero means less: 38 of its 58 mutex waits could not be judged, because a normal mode trace has no owner and no priorities. Only a wide mode capture can rule an inversion out.

### Mutex priority inheritance boosts: none

Both reports say `Priority inheritance boosts: 0`. That agrees with `traceprinter`: no thread's priority changed while another thread waited on a mutex it held. With no inversion-prone waits there was nothing for mutex inheritance to fix.

### Longest mutex waits

- `wide.kev`: 157.0 us, `io-sock` tid 27 (`resmgr chan 2`, priority 21) on mutex `0x1fc16cc8f8` held by tid 33 (`virtio_mmio0 irq 78`, priority 21), 1.821 s into the trace.
- `boot.kev`: 109.0 us, `io-sock` tid 20 (`pf purge`), 457.91 ms into the trace. It is a condvar requeue: tid 15 (`clock (0)`) signalled the condvar while holding its mutex.
- Per process on `wide.kev`: `io-sock` 21 waits, worst 157.0 us; `devb-virtio` 14 waits, worst 23.0 us; `procnto` 6 waits, worst 14.0 us.

Mutex contention on this idle system is rare and short: no wait reached a fifth of a millisecond.

### Semaphore waits

The worst semaphore wait is 2.008 s on `wide.kev` (`io-sock` tid 5, `in6m_free taskq`) and 2.004 s on `boot.kev` (`io-sock` tid 4). This is not a latency. The thread was parked on a semaphore when the trace began (its only event is the state `tracelogger` logs at the start) and was still parked when it ended. It is an idle worker waiting for work. ichnos reports it as the worst wait and marks it `(open at trace start and end)`.

### Wakeup latency

`wide.kev` has 3,859 wakeups (a blocked thread made ready, until it runs). The median of the per-thread p99 values is 45.1 us. The worst:

- `tracelogger` tid 3 (priority 10): 57 wakeups, p50 33.0 us, max 892.9 us.
- `io-sock` tid 20 (`pf purge`) and tid 15 (`clock (0)`), priority 21: max 138.2 us each.
- `io-sock` tid 33 (`virtio_mmio0 irq 78`): max 127.5 us.

The `tracelogger` worst case is ordinary preemption: during those 892 us CPU 0 ran `io-sock` tid 27 and `procnto` tid 15, both at priority 21, above `tracelogger`'s 10. CPU 1 ran its idle thread at moments during that window, so the thread was not only waiting for a free CPU; the trace does not say why it was not moved there.

### Priority inheritance through messages

QNX also passes priority through message passing: a server thread that receives a message runs at the sender's priority. `traceprinter` shows this happening on `wide.kev`, and ichnos does not report it:

- `procnto` `proc_pool_thread` tids 15 and 16 (priority 10) ran at 11 and at 21 while serving clients; I counted 6 raises above 10 for tid 15 and 9 for tid 16. For example, at tick `0x09a2d547` tid 15 runs at 21 right after `io-sock` tid 32 (priority 21) sends to pid 1.
- `devb-virtio` tid 4 (`async_io`, priority 10) ran at 21 after a timer pulse at tick `0x069ccf60`.

ichnos's boost table covers mutex inheritance only, so it shows 0 here.

## Cross-checked against traceprinter

| finding | ichnos | traceprinter |
|---------|--------|--------------|
| worst mutex wait, `wide.kev` | 157.0 us, tid 27 on `0x1fc16cc8f8`, owner tid 33, at 1.821 s | `SYNC_MUTEX_LOCK` at `0x0d567169` with owner word `0x700c0021` (tid 33), `THMUTEX` at `0x0d5678fb`, `THREADY` at `0x0d569f4f`: 9,812 ticks = 156.992 us |
| worst mutex wait, `boot.kev` | 109.0 us, `io-sock` tid 20, at 457.91 ms | `SYNC_CONDVAR_SIGNAL` by tid 15 at `0x087fbdfd`, tid 20 `THMUTEX` at `0x087feb28`, `THREADY` at `0x088005c4`: 108.992 us |
| worst semaphore wait, `wide.kev` | 2.008 s, `io-sock` tid 5, from 671 us | single event for that thread, `THSEM` at `0x068e5264`, nothing after it |
| `tracelogger` worst wakeup | 892.9 us | `THREADY` at `0x0bf8334d`, `THRUNNING` at `0x0bf90d13`: 892.0 us (ichnos reads the max from a latency histogram, which rounds) |
| mutex wait count, `wide.kev` | 44 | 25 `THMUTEX` + 19 `THMUON_MUTEX` |
| mutex boosts | 0 | the only priority changes are on `procnto` tids 15, 16 and `devb-virtio` tid 4, all message or pulse driven |

Process names in the Chrome export match the `PROCCREATE_NAME` events (after `exec`, for the script's children). Every ichnos number I checked matched the raw events.

## Bugs and gaps found

1. **The gate fails a wide mode trace and tells me to record in wide mode.** `ichnos gate wide.kev --all` against a baseline made from the same file fails `waits_resolved` with "19 mutex wait(s) ichnos could not judge ... record with tracelogger -w". The trace was recorded with `-w`. The 19 waits are all `THMUON_MUTEX` (thread state 26), entered inside kernel calls such as `MSG_RECEIVEV`, `MSG_READV` and `CONNECT_DETACH`, never after a `SYNC_MUTEX_LOCK`; for example `devb-virtio` tid 14 at tick `0x0c01464d`, after `MSG_READV` at `0x0c01439d`. They are kernel-internal locks with no address or owner in the trace, so no capture mode can resolve them. ichnos files them as mutex waits and counts them as unresolved. Any trace with one such wait fails this check; both of my plain captures have them (19 in `wide.kev`, 9 in `boot.kev`). Fixed: ichnos now counts kernel-internal mutex waits as mutex waits but not as unresolved, and `ichnos gate wide.kev --all` against its own baseline passes. Traces under load later failed the same check for other causes, such as lock calls that read no owner; ichnos now sorts those by cause too and fails only on waits with no thread priorities (see "Measured: stock QNX under heavy load" in the README).
2. **Waits open at both ends are reported as worst waits.** A thread parked for the whole capture shows up as a 2 s "worst semaphore wait" starting at the trace's initial state dump, with nothing in the text to mark it as open. Fixed: a wait whose thread was already blocked when it first appeared (directly, or right after the `THCREATE` of the initial dump) is marked `open_at_start` in JSON, one still blocked at the end `open_at_end`, and the report's worst column says so: `2.004 s (open at trace start and end)`.
3. **`--all` text does not say which process a thread is in.** The wait table prints `tid 20`, but 31 processes share small tids. JSON has the pid; the text and Markdown reports should print it (and the process name). Fixed: when the report covers more than one process, the wait table names threads as `pid/tid process`, for example `126988/20 io-sock`, and the JSON lists the processes in scope with their names.
4. **Per-thread wakeup latency is JSON only.** On a trace without the demo's markers the text report says "no latency markers in this trace" and shows no latency at all, although the JSON has a wakeup histogram for every thread. Fixed: such a report adds a "Worst wakeup latency" table with the five threads whose wakeup took longest.
5. **Message-passing priority inheritance is not reported**, as above.

`ichnos report boot.kev --all` now ends like this:

```text
Worst wakeup latency: 5 of 48 threads
  thread                 name         wakeups  p50       p99       max
  253969/4 tracelogger   -            28       42.2 us   1.32 ms   1.32 ms
  1/6 procnto-smp-instr  clock_cpu_1  142      16.1 us   69.1 us   1.13 ms
  1/1 procnto-smp-instr  idle_cpu_0   1        469.0 us  469.0 us  469.0 us
  28679/4 devb-virtio    async_io     6        25.1 us   246.8 us  246.8 us
  126988/15 io-sock      clock (0)    64       38.1 us   191.5 us  191.5 us

Worst sync waits
  kind       waits  worst                                  object  waiter             owner  at
  mutex      58     109.0 us                               -       126988/20 io-sock  -      457.91 ms
  semaphore  28     2.004 s (open at trace start and end)  -       126988/4 io-sock   -      738.0 us
```

## Limits

- QEMU emulates the CPUs in software, so the absolute times are not hardware latencies.
- Each trace is about 2 s of an idle system. For stock QNX under network, disk and CPU load (107 captures of 8 s, no inversion found), see the README section "Measured: stock QNX under heavy load".
- Only `wide.kev` can rule inversions out; `boot.kev` lacks the owners and priorities to judge most waits.
- I checked a handful of findings against `traceprinter` by hand, not every number.
