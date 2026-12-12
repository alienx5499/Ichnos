# Large traces

ichnos reads a `.kev` file as a stream: one cursor per CPU over the file, merged by timestamp, with no whole-trace buffering. I wanted to check that claim on a file far bigger than my captures, so I measured a 2 GiB trace.

## The 2 GiB trace is synthetic

The big trace is not a real capture. It is `fixtures/inversion-bad.kev` (a real 6 s, 2 CPU QNX 8.0 capture with 16 priority inversions) repeated 2849 times. The header and syspage are copied once. Each repeat shifts every timestamp forward by the fixture's span (last minus first timestamp, plus one cycle), rewrites the clock words in the TIME control events to match, and continues the per-CPU BUFFER sequence numbers, so time stays monotonic per CPU and every kernel buffer stays well formed.

I made it synthetic because my captures come off a QEMU target over its serial console, and pulling a real 2 GB trace through that link is impractical.

What this proves:

- Memory: reading events does not buffer the trace. Peak RSS stays between 10 and 22 MB for a 2 GiB, 61.6 million event file, and the part that grows is the list of findings (see below).
- Throughput: how fast the reader and analyser chew through this kind of event mix on one core.
- Correctness at scale: the 2849 x repeat reports 2849 x 16 = 45584 inversions, the exact multiple.

What it does not prove:

- How ichnos behaves on a different real workload: other event mixes, many more threads, heavy combine events or dropped buffers.
- Timing with a cold disk cache. The file had just been written, so it was likely in the page cache.

## Generating it

The generator is a small workspace tool, `tools/kev-synth` (`publish = false`, not part of the `ichnos` binary). It writes at least the requested size in whole repeats, then reads the result back with `SortedReader` and fails unless the event count equals repeats x the fixture's count and the last timestamp is where it should be.

```sh
cargo build --release -p kev-synth -p ichnos-cli
./target/release/kev-synth fixtures/inversion-bad.kev 2G big/synth-2g.kev
# wrote 2147647901 bytes: 2849 repeats of fixtures/inversion-bad.kev
# verified: 61618172 events = 2849 x 21628, time monotonic per CPU
```

Generation plus the read-back check took 5.3 s with a peak RSS of 5.3 MB.

`cargo test -p kev-synth` builds a 3 x repeat in a temp dir and asserts 3 x the event count and 3 x 16 = 48 inversions. `ichnos inversions` on the same 3 x file prints 48 lines.

## Commands measured

Each run was wrapped in `/usr/bin/time -l` (wall time is `real`, peak memory is `maximum resident set size`):

```sh
./target/release/ichnos baseline -o base.json fixtures/inversion-fixed.kev
/usr/bin/time -l ./target/release/ichnos report     big/synth-2g.kev
/usr/bin/time -l ./target/release/ichnos inversions big/synth-2g.kev
/usr/bin/time -l ./target/release/ichnos gate --baseline base.json big/synth-2g.kev
```

The same three commands ran on `fixtures/inversion-bad.kev` for contrast. `gate` exits 1 on both traces because the bad trace regresses against the fixed baseline, which is the expected result.

## Machine

- `hw.model`: Mac17,7 (Apple M5 Max)
- `hw.memsize`: 38654705664 (36 GiB)
- `hw.ncpu`: 18 (`hw.perflevel0.physicalcpu` 6, `hw.perflevel1.physicalcpu` 12)
- macOS 27.2.1, rustc 1.98.0, release profile, `powermode` 2 (AC power)

## Results

2 GiB synthetic trace: 2147647901 bytes, 61618172 events, 17098 s of trace time. MB is 10^6 bytes.

| Command | Run | Wall time | Peak RSS | Events/s | MB/s | Inversions |
|---|---|---|---|---|---|---|
| `report` | 1 | 7.12 s | 10.6 MB | 8.65 M | 301 | 45584 in summary |
| `report` | 2 | 7.14 s | 10.6 MB | 8.63 M | 300 | 45584 in summary |
| `inversions` | 1 | 7.11 s | 21.7 MB | 8.67 M | 302 | 45584 |
| `inversions` | 2 | 7.16 s | 21.7 MB | 8.61 M | 299 | 45584 |
| `gate` | 1 | 7.12 s | 10.6 MB | 8.65 M | 301 | 45584 (FAIL) |
| `gate` | 2 | 7.13 s | 10.6 MB | 8.64 M | 301 | 45584 (FAIL) |

One warm-up `report` ran first, so the file was in the page cache. These runs include the semaphore stall and message-passing finders.

Real 757 KB fixture: 757 KB, 21628 events, 6 s of trace time.

| Command | Wall time | Peak RSS | Inversions |
|---|---|---|---|
| `report` | under 0.01 s | 4.9 MB | 16 in summary |
| `inversions` | under 0.01 s | 4.8 MB | 16 |
| `gate` | under 0.01 s | 4.9 MB | 16 (FAIL) |

The fixture runs finish below the 0.01 s resolution of `/usr/bin/time`, so I give no rate for them.

## Reading the numbers

The file grew about 2800 times and peak RSS grew from about 4.9 MB to 10.6 MB for `report` and `gate`. That growth is not the event stream: ichnos keeps one record per inversion found, and this file has 45584 of them. `inversions` sits higher, at 21.7 MB, because it formats every output line before printing. So memory grows with the number of findings, not with the number of events read. I did not measure a big trace with few findings.

Throughput was steady at 8.6-8.7 million events per second (299-302 MB/s) across all six big runs. ichnos runs on a single thread, so the other cores sat idle.

## Before and after the speed work

Four commits made the analysis about twice as fast on these traces without changing any output:

1. `perf(core): judge semaphore waits per process instead of per ready thread`
2. `perf(core): look up an ipc wait's server once per cut`
3. `perf(core): check ipc boosts only for the threads an event touches`
4. `perf(core): hash trace thread keys with a cheap hasher`

They touch only `sem.rs`, `ipc.rs`, `ipc_link.rs`, `timeline.rs`, `fast_map.rs` and `lib.rs` in `crates/ichnos-core`. I measured two builds that differed only in those files: "before" is the parent of the first commit and "after" is the fourth.

To rebuild both:

```sh
first=$(git log -1 --format=%h --grep='judge semaphore waits per process')
last=$(git log -1 --format=%h --grep='hash trace thread keys')
git worktree add ../ichnos-before "$first~1"
git worktree add ../ichnos-after "$last"
(cd ../ichnos-before && cargo build --release -p ichnos-cli)
(cd ../ichnos-after && cargo build --release -p ichnos-cli)
cargo build --release -p kev-synth
./target/release/kev-synth fixtures/inversion-bad.kev 128M big/s-128m.kev
./target/release/kev-synth fixtures/inversion-bad.kev 512M big/s-512m.kev
./target/release/kev-synth fixtures/inversion-bad.kev 2G big/synth-2g.kev
```

Each trace was timed with `/usr/bin/time -l ../ichnos-<build>/target/release/ichnos report <trace>`: one warm-up run, then 5 runs per build with before and after alternated. The table gives the fastest and slowest of the 5. Same machine as above.

| Trace | Events | Before | After | Speedup | Peak RSS (both) |
|---|---|---|---|---|---|
| 128 MiB | 3.87 M | 0.95 to 0.97 s | 0.45 to 0.46 s | 2.1x | 5.4 MB |
| 512 MiB | 15.4 M | 3.82 to 3.94 s | 1.81 to 1.98 s | 2.1x | 6.1 MB |
| 2 GiB | 61.6 M | 14.99 to 15.56 s | 7.10 to 7.19 s | 2.1x | 10.6 MB |

The ranges do not overlap at any size. Both builds here ran in the same session, so this table is the before and after comparison. The README quotes a later 5-run measurement on an idle machine, 6.64 to 6.68 s, from [bench/RESULTS.md](../bench/RESULTS.md). The 2-run table in [Results](#results) was a separate session after the same commits and falls inside it.

Output check: both builds ran `report --all`, `report`, `report --all --format json` and `inversions` on every `.kev` file in `fixtures/` and on the 128 MiB trace, and every output was byte-identical.

I also tried a stress case with about 3,400 threads, made with a change to `kev-synth` that I did not commit. Its numbers are not here, because nobody can rebuild that trace from this repository.
