# MCP server

`ichnos mcp` serves the analysis as [Model Context Protocol](https://modelcontextprotocol.io) tools, so an AI assistant such as Claude Code or Claude Desktop can read QNX traces through ichnos. The assistant explains; ichnos supplies every number.

The server speaks JSON-RPC 2.0 on stdin and stdout, one message per line (protocol version 2025-06-18; 2025-03-26 and 2024-11-05 are accepted too). It only reads the files it is given, writes nothing to disk and prints nothing but protocol messages on stdout. It stops when its input closes.

## Register it

Claude Code:

```sh
claude mcp add ichnos -- ichnos mcp
```

Claude Desktop, in `claude_desktop_config.json`:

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

Use the full path to the binary if `ichnos` is not on the `PATH` the client sees. Relative trace paths are resolved against the server's working directory, so absolute paths are the safe choice in a desktop client.

## Tools

| Tool | Arguments | Returns |
|---|---|---|
| `summarize_trace` | `path`, scope | The ichnos summary as JSON (inversions, boosts, threads, semaphore stalls, message-passing inversions and boosts each capped at 50, with counts of what was left out) and the text report `ichnos report` prints. |
| `list_inversions` | `path`, scope, `limit` (default 50, at most 500) | One entry per mutex inversion: `kind` `mutex`, index, start and duration (ms and ns from trace start), mutex, waiter, owner, `chain_end`, medium (tid, pid, priority), `medium_ns`, CPU, and one sentence written by ichnos. Says how many were omitted. When the trace has them, message-passing inversions (`ipc_inversions`, `kind` `ipc`) and semaphore stalls (`sem_stalls`, `kind` `sem`) follow, with their totals and the same `kind` that prefixes them in `ichnos inversions`. The sentence is prose for an agent, not the `ichnos inversions` line. |
| `explain_inversion` | `path`, `index`, scope | The facts for one inversion, whether a priority inheritance boost of the holder was recorded during it, the standard remedies with the trace's own numbers filled in, and what a trace cannot tell. |
| `gate` | `traces`, `baseline`, `max_regress` (default `20%`), `fail_on_inversion`, scope | Pass, fail or skip per check, with the same messages as `ichnos gate`, and the overall result. |

The scope arguments are the CLI's: `pid` (a process id), `all` (every process; not with `pid`) and `min_inversion` (for example `100us`).

An inversion sentence reads like this:

```
tid 4 (prio 30) waited 20.42 ms for mutex 0x1ecbaf8af0 held by tid 2 (prio 10) while tid 3 (prio 20) ran on cpu 0
```

Bad arguments (a missing path, `pid` with `all`, an unknown tool) come back as JSON-RPC errors. A trace that cannot be read, a path that is not a regular file, or an index out of range comes back as a tool result with `isError: true` and a message.

## Example conversation

1. I ask: "Does `fixtures/inversion-bad.kev` have priority inversions?"
2. The assistant calls `list_inversions` and answers with the count (16) and the sentences ichnos wrote.
3. I ask: "Explain the first one."
4. The assistant calls `explain_inversion` with `index` 0 and relays what ichnos found: no priority inheritance boost was recorded, so the prio 10 holder ran below the prio 20 thread for 20.42 ms. It lists the remedies ichnos gave and says that the source line and the intent are not in the trace.
5. I ask: "Would this pass CI against my baseline?"
6. The assistant calls `gate` and reports each check as ichnos stated it.

## Numbers come from ichnos

Every time, duration, thread id, priority, address and count in an answer should be one a tool returned. The server tells the client this in its `initialize` reply. When I ask something the tools do not answer, such as which line of code held the mutex, the right answer is that the trace does not say.
