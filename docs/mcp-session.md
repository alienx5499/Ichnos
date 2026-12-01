# A real MCP session

This is a cleaned copy of one real session, run on 1 December 2026. I started Claude Code in print mode (`claude -p`, model `claude-opus-5-5`) from the repository root with only the ichnos server registered (the release binary `target/release/ichnos`, args `["mcp"]`). The tool calls and the final answer are as recorded. I trimmed long tool results and marked each one as trimmed, but I changed nothing inside them.

## The prompt

> Find the priority inversions in fixtures/inversion-bad.kev, explain the worst one, and tell me whether the fixed build in fixtures/inversion-fixed.kev removes it. Quote only numbers the ichnos tools return.

## Tool calls

### 1. `list_inversions` on the bad trace

```json
{"path": "fixtures/inversion-bad.kev"}
```

Result (trimmed): `total` 16, `omitted` 0. Every entry is a mutex inversion with the same sentence shape, for example index 14:

```text
tid 4 (prio 30) waited 25.01 ms for mutex 0x1ecbaf8af0 held by tid 2 (prio 10) while tid 3 (prio 20) ran on cpu 0
```

| Index | Wait (ms) | Index | Wait (ms) |
| ----- | --------- | ----- | --------- |
| 0     | 20.42     | 8     | 18.91     |
| 1     | 15.26     | 9     | 25.01     |
| 2     | 20.42     | 10    | 11.43     |
| 3     | 23.46     | 11    | 13.13     |
| 4     | 23.45     | 12    | 15.92     |
| 5     | 23.42     | 13    | 17.38     |
| 6     | 25.01     | 14    | 25.01     |
| 7     | 23.47     | 15    | 14.69     |

The exact durations behind the three 25.01 ms rows are 25,006,992 ns (index 6), 25,008,992 ns (index 9) and 25,014,000 ns (index 14).

### 2. `list_inversions` on the fixed trace

```json
{"path": "fixtures/inversion-fixed.kev"}
```

Result:

```json
{"inversions":[],"omitted":0,"total":0}
```

### 3. `explain_inversion` on the worst one

```json
{"path": "fixtures/inversion-bad.kev", "index": 14}
```

Result (trimmed):

```json
{
  "boost": {
    "boosted": false,
    "boosts_during": 0,
    "boosts_in_scope": 0,
    "finding": "The trace records no priority inheritance boost of the holder on mutex 0x1ecbaf8af0 during this inversion (0 boost(s) in the whole analysed scope). A mutex using PTHREAD_PRIO_INHERIT would have raised tid 2 (prio 10) to prio 30 while the waiter was blocked."
  },
  "facts": {
    "index": 14,
    "duration_ns": 25014000,
    "start_ms": 3967.026,
    "cpu": 0,
    "mutex": "0x1ecbaf8af0",
    "waiter": {"tid": 4, "priority": 30},
    "owner": {"tid": 2, "priority": 10},
    "medium": {"tid": 3, "priority": 20}
  },
  "remedies": [
    "Priority inheritance: create the mutex with pthread_mutexattr_setprotocol(&attr, PTHREAD_PRIO_INHERIT) so the holder runs at the waiter's prio 30 while it is blocked.",
    "Priority ceiling: pthread_mutexattr_setprotocol(&attr, PTHREAD_PRIO_PROTECT) with pthread_mutexattr_setprioceiling at prio 30 or above, so any holder runs at least that high.",
    "Shorten the critical section: the waiter's 25.01 ms wait is bounded by how long the holder keeps mutex 0x1ecbaf8af0.",
    "Avoid sharing the mutex across priority bands: prio 30 and prio 10 threads use mutex 0x1ecbaf8af0 while a prio 20 thread runs between them."
  ],
  "unknown": [
    "Which source lines took and held the mutex: the trace has addresses and thread ids, not code locations.",
    "Which protocol the mutex was created with: the trace records boosts, not mutex attributes.",
    "Why the threads have these priorities and whether the sharing is intended: that is design intent, not trace data."
  ]
}
```

### 4. `summarize_trace` on the fixed trace

```json
{"path": "fixtures/inversion-fixed.kev"}
```

Result (trimmed to the fields the answer uses):

```json
{
  "boosts": "40 entries, each tid 2 raised from prio 10 to prio 30 while tid 4 (prio 30) waited",
  "omitted": {"boosts": 0, "inversions": 0, "threads": 0},
  "inversion_totals": {"count": 0, "max_ns": 0, "total_ns": 0},
  "waits": {
    "mutex": {"count": 40, "worst": {"duration_ns": 1840992, "waiter": {"tid": 4}, "owner": {"tid": 2}}},
    "semaphore": {"count": 0, "worst": null}
  },
  "markers": {"loops": 300, "deadline_misses": 0},
  "run_summary": "ichnos-demo mode=fixed loops=300 misses=0 max_wake_us=6997 max_lock_wait_us=1871 max_response_us=2081"
}
```

## The final answer

The answer below is the agent's own text, unchanged.

---

## Inversions in `fixtures/inversion-bad.kev`

ichnos finds **16 priority inversions**. All 16 have the same shape:

- **Waiter:** tid 4 (prio 30)
- **Mutex:** `0x1ecbaf8af0`
- **Holder:** tid 2 (prio 10)
- **Thread running instead:** tid 3 (prio 20), on cpu 0

The waits run from 11.43 ms (index 10) to 25.01 ms.

### The worst one: index 14

ichnos describes it this way: *"tid 4 (prio 30) waited 25.01 ms for mutex 0x1ecbaf8af0 held by tid 2 (prio 10) while tid 3 (prio 20) ran on cpu 0."* It starts at 3967.026 ms and lasts 25,014,000 ns. Index 6 and index 9 also round to 25.01 ms, but index 14 is slightly longer.

Here is what happened. The prio-30 thread was blocked on a mutex held by the prio-10 thread. The prio-20 thread outranked the holder, so it ran instead. The holder never got the CPU to release the mutex, so the highest-priority thread waited behind a medium-priority thread it doesn't share anything with.

ichnos found **0 priority inheritance boosts** in the whole trace. With `PTHREAD_PRIO_INHERIT`, tid 2 would have run at prio 30 while tid 4 was blocked, and tid 3 couldn't have preempted it. The other fixes ichnos suggests are:
- a priority ceiling (`PTHREAD_PRIO_PROTECT`) at prio 30 or higher
- a shorter critical section
- not sharing this mutex across priority bands

ichnos can't tell from the trace which source lines take the mutex or which protocol the mutex was created with.

## Does `fixtures/inversion-fixed.kev` remove it? Yes.

- **No inversions:** `list_inversions` returns a total of 0, and the summary's inversion totals are count 0, max 0 ns.
- **Inheritance now runs:** the summary records priority inheritance boosts of tid 2 from prio 10 to prio 30 while tid 4 (prio 30) waited. None are omitted. In the bad trace there were none.
- **Waits are short:** there are 40 mutex waits, and the worst is 1,840,992 ns (tid 4 waiting on tid 2).
- **Deadlines met:** 0 deadline misses over 300 loops. The run summary reports `max_lock_wait_us=1871` and `max_response_us=2081`.

So the fixed build removes the inversion: the lock holder is raised to the waiter's priority, and the longest wait goes from 25.01 ms to about 1.84 ms. The two traces come from different process IDs (569362 and 602130), but the thread IDs and priorities match.

---

## Run stats

6 turns, 17.9 s, 118,455 tokens in total (1,749 of them output), as reported by the session's result event. The agent did not call `gate`.

## Check it yourself

I replayed the same four calls against the release binary over stdio, and each result matched the session's result exactly:

```sh
cargo build --release
printf '%s\n' \
  '{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"replay","version":"1"}}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"explain_inversion","arguments":{"path":"fixtures/inversion-bad.kev","index":14}}}' \
  | ./target/release/ichnos mcp
```
