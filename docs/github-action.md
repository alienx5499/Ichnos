# GitHub Action

`action.yml` at the repository root is a composite action that builds ichnos, gates candidate traces against a baseline, uploads the JUnit report and writes the gate output to the job summary.

## Usage

Record a baseline from known-good traces once and commit it:

```sh
ichnos baseline traces/good-*.kev -o baseline.json
```

Then gate new captures in a workflow:

```yaml
jobs:
  latency:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: alienx5499/Ichnos@main
        with:
          traces: traces/candidate-*.kev
          baseline: baseline.json
          max-regress: 20%
```

The action runs on Linux and macOS runners and needs no QNX installation. Failed checks show up as `::error` annotations on the run.

## Inputs

| Input | Required | Default | Meaning |
|-------|----------|---------|---------|
| `traces` | yes | | Candidate `.kev` traces, space-separated paths or globs (`**` works). A glob that matches nothing fails the step with exit code 2. |
| `baseline` | yes | | Baseline JSON written by `ichnos baseline`. |
| `max-regress` | no | `20%` | Allowed growth of each metric's median over the baseline median. |
| `fail-on-inversion` | no | `true` | `true` fails when any candidate has a priority inversion; `false` only gates the metrics. |
| `junit` | no | `ichnos-gate.xml` | JUnit report path, uploaded as artifact `ichnos-gate-<job id>` even when the gate fails. Empty skips the report. |
| `ref` | no | | Git ref (tag, branch or commit) of ichnos to build. Empty builds the copy of the action that `uses:` pinned. |

## Outputs

| Output | Meaning |
|--------|---------|
| `exit-code` | Exit code of `ichnos gate`. |

## Exit codes

| Code | Meaning |
|------|---------|
| 0 | Every check passed. |
| 1 | A metric regressed past `max-regress`, or a priority inversion was found with `fail-on-inversion: true`. |
| 2 | Usage error: no trace matched, a bad input value, or an unreadable or corrupt trace or baseline. |

A non-zero code fails the step. To keep the job going and act on the result, give the step an `id` and `continue-on-error: true`, then read `steps.<id>.outputs.exit-code`; the `action-selftest` job in `.github/workflows/ci.yml` does this.

The build is cached with `actions/cache`, keyed on the runner OS, the action's `Cargo.lock` and `ref`, so later runs skip most of the compile.
