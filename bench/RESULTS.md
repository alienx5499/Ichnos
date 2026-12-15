# Benchmark results

Measured on 15 Dec 2026. Every number comes from the scripts in this folder; raw output is in `raw/`. Nothing is rounded in ichnos's favour: medians are over 5 runs after one discarded warm-up run (file in page cache), with min and max beside them. MB is 10^6 bytes.

## Machine and tools

| Item | Value |
|---|---|
| CPU | Apple M5 Max (`machdep.cpu.brand_string`), 18 logical CPUs (`hw.ncpu`) |
| RAM | 38654705664 bytes, 36 GiB (`hw.memsize`) |
| OS | macOS 27.2.1, build 26B131 (`sw_vers`) |
| ichnos | `ichnos 0.1.0` (`ichnos --version`), `cargo build --release` |
| rustc | 1.98.0 (88d9e12ae 2026-08-18) |
| Conditions | Idle machine for the whole run: other apps closed, on power |
| Timing | `/usr/bin/time -l` (wall = `real`, 10 ms resolution; peak = `maximum resident set size`). hyperfine is not installed. |

Reproduce: `cargo build --release -p ichnos-cli -p kev-synth -p kev-loadall`, then `TRACE_DIR=<folder outside the repo> bench/speed-memory.sh`, `bench/accuracy.sh`, `bench/gate.sh`, `bench/traceprinter-check.sh`. Generated traces live in `TRACE_DIR`, not in the repo.

## 1. ichnos vs QNX traceprinter (2 GiB trace)

The trace is synthetic, as `docs/large-traces.md` says: `fixtures/inversion-bad.kev` repeated 2849 times by `kev-synth` (2147647901 bytes, 61618172 events). There is no real 2 GiB capture.

| Command | Wall s (median / min / max) | Peak RSS (median / min / max) |
|---|---|---|
| `ichnos report synth-2G.kev` | 6.30 / 6.26 / 6.34 | 10.42 MB / 10.39 MB / 10.45 MB |
| `traceprinter synth-2G.kev > /dev/null` | skipped | skipped |

traceprinter was skipped: the SDP host tool on this Mac (`~/qnx800/host/linux/x86_64/usr/bin/traceprinter`) is a Linux x86-64 ELF and fails with "cannot execute binary file: Exec format error" (exit 126) on macOS (`raw/traceprinter-check.txt`, `raw/traceprinter-run.txt`). `QNX_HOST` is unset. It was not run in the QEMU guest, because emulated and native timings are not comparable. No speed or memory comparison with traceprinter is claimed.

Earlier 5-run measurements of the same trace: 7.10 to 7.19 s ([docs/large-traces.md](../docs/large-traces.md)), then 6.64 to 6.68 s on 12 Dec. This run, on an idle machine after three decoder and timeline speedups that leave every report byte-identical on all 885 QEMU captures: 6.26 to 6.34 s (median 6.30 s, 9.78 M events/s). Wall time on a laptop varies between sessions; peak memory matched both times.

## 2. Streaming vs load everything

Baseline: `tools/kev-loadall` reads the whole file with `fs::read`, parses every event into a `Vec` with the repo's `SortedReader`, then runs the same `analyze` call. Both tools find 45584 inversions on the 2 GiB trace (`raw/loadall-2G.1.out`, `raw/report-2G.1.out`).

| Trace | `report` peak RSS | load-everything peak RSS | Saved | `report` wall s (median) | load-everything wall s (median) |
|---|---|---|---|---|---|
| 2 GiB | 10.42 MB | 7380.43 MB | 99.86% | 6.30 | 6.81 |

The baseline is deliberately naive (file bytes and the event Vec both held), so the saving is against that worst case, not against a tuned in-memory reader.

## 3. Scaling

Traces cut by `kev-synth` in whole repeats of the fixture, so every cut is on an event boundary; each was read back and verified by the tool (the tool prints "verified: N events = repeats x 21628" on each cut).

| Trace (bytes, events) | `report` wall s (med / min / max) | `report` peak RSS MB (med / min / max) | Load-everything peak RSS MB (median) |
|---|---|---|---|
| 269118493 B, 7721196 ev | 0.78 / 0.78 / 0.78 | 5.44 / 5.41 / 5.44 | 928.33 |
| 537479837 B, 15420764 ev | 1.57 / 1.56 / 1.59 | 5.98 / 5.90 / 5.98 | 1849.72 |
| 1074202525 B, 30819900 ev | 3.13 / 3.13 / 3.17 | 8.40 / 8.40 / 8.44 | 3694.30 |
| 2147647901 B, 61618172 ev | 6.30 / 6.26 / 6.34 | 10.42 / 10.39 / 10.45 | 7380.43 |

Time scales linearly with size. Peak RSS is not strictly flat: it grew from 5.44 to 10.42 MB (1.9x) while the input grew 8x. The load-everything baseline grew about 8x. The growth in `report` is consistent with the README's explanation (one record per inversion found, and these traces have 357 x 16 up to 2849 x 16 of them), but I did not run a large trace with few findings, so that cause is not verified here.

## 4. Detection accuracy on fixtures

Ground truth: the demo is built to cause an inversion in the "bad" modes and to prevent it in the "fixed" modes. No fixture has a per-inversion ground-truth count. The trace also carries the demo's own summary line (user event 2) with the deadline misses it counted itself; that is an independent second check.

| Fixture | Expected | ichnos finding | False positives | Demo's own misses | ichnos deadline misses |
|---|---|---|---|---|---|
| `inversion-bad` (mutex, no inheritance) | inversion | 16 mutex inversions | 0 | 16 | 16 |
| `inversion-fixed` (inheritance on) | none | 0 | 0 | 0 | 0 |
| `inversion-ipc-bad` (fixed-priority channel) | inversion | 74 message-passing inversions | 0 | 72 | 72 |
| `inversion-ipc-fixed` | none | 0 | 0 | 0 | 0 |
| `inversion-sem` (semaphore) | stall | 13 semaphore stalls | 0 | 12 | 12 |

Detected 3 of 3 broken fixtures, 0 false alarms on 2 of 2 fixed fixtures. Inversion counts are not equal to deadline misses (74 vs 72, 13 vs 12); I did not check which individual inversions caused a miss. Five fixtures is a small sample. On the 770 repeat captures in `qnx/capture/out/matrix/results.csv` (not re-run by me; I only re-tallied the CSV), 462 broken runs all have a finding and 308 fixed runs have none (`raw/accuracy.csv` covers only the fixtures).

## 5. CI gate cost

`ichnos baseline fixtures/inversion-fixed.kev -o bench/raw/gate-baseline.json`, then `ichnos gate fixtures/inversion-bad.kev --baseline bench/raw/gate-baseline.json --fail-on-inversion` (exit 1 each time, as intended; 9 of 10 checks fail, `raw/gate-one-run.txt`). One call is below `/usr/bin/time`'s 10 ms resolution, so each of the 5 timed runs is a batch of 50 calls.

| Batch of 50 calls, wall s (median / min / max) | Per call (median) |
|---|---|
| 0.29 / 0.28 / 0.29 | 5.8 ms |

## Summary of verified claims

1. `ichnos report` reads a 2 GiB, 61.6 M event trace in a median 6.30 s (6.26 to 6.34) with 10.42 MB peak RSS: `TRACE_DIR=... bench/speed-memory.sh`.
2. The same analysis after loading the whole file and all events into memory peaks at 7380.43 MB, so streaming uses 99.86% less memory on that trace: same script, `raw/loadall-2G.csv` vs `raw/report-2G.csv`.
3. Time is linear from 256 MiB to 2 GiB and peak RSS stays under 11 MB (5.44 to 10.42 MB, not constant): `raw/report-*.csv`.
4. 3 of 3 broken fixtures are flagged and 0 of 2 fixed fixtures are, and ichnos's deadline-miss counts equal the demo's own in all 5: `bench/accuracy.sh`.
5. The CI gate costs a median 5.8 ms per call on the bad fixture and exits 1: `bench/gate.sh`.
