#!/usr/bin/env bash
#
# Copyright (c) 2026, Prabal Patra. All rights reserved.
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
#

# Section 5: the cost of the CI gate. One gate call is shorter than the 10 ms
# resolution of /usr/bin/time, so each timed run is a batch of BATCH calls and
# the cost per call is the batch time divided by BATCH.
#
#   ./gate.sh
#   BATCH=100 ./gate.sh
set -euo pipefail
source "$(dirname "$0")/lib.sh"

usage() {
    cat <<EOF
gate.sh builds a baseline from fixtures/inversion-fixed.kev, then times
ichnos gate on fixtures/inversion-bad.kev with --fail-on-inversion, in batches of
BATCH calls, RUNS times. The gate is expected to fail here and exit 1.

  gate.sh          run it
  gate.sh --help   show this text (-h works too)

Settings read from the environment, with their defaults:
  BATCH   gate calls per timed run   (50)
  RUNS    timed runs   (5)
EOF
}

main() {
    case "$#:${1:-}" in
        0:) ;;
        1:-h | 1:--help)
            usage
            return 0
            ;;
        *)
            printf 'gate: cannot use %s (see gate.sh --help)\n' "'$*'" >&2
            return 2
            ;;
    esac
    export BATCH=${BATCH:-50} ICHNOS REPO
    export BASE=$RAW/gate-baseline.json
    "$ICHNOS" baseline "$REPO/fixtures/inversion-fixed.kev" -o "$BASE" >"$RAW/gate-baseline.txt" 2>&1
    # The gate fails on purpose here, so the batch ends with true.
    measure "gate-bad-x$BATCH" bash -c 'for ((j = 0; j < BATCH; j++)); do
        "$ICHNOS" gate "$REPO/fixtures/inversion-bad.kev" --baseline "$BASE" --fail-on-inversion
    done; true'
    local rc=0
    "$ICHNOS" gate "$REPO/fixtures/inversion-bad.kev" --baseline "$BASE" --fail-on-inversion >"$RAW/gate-one-run.txt" 2>&1 || rc=$?
    echo "exit $rc" >>"$RAW/gate-one-run.txt"
    local med min max
    read -r med min max < <(stat_col "$RAW/gate-bad-x$BATCH.csv" 2)
    echo "batch of $BATCH: median $med s, min $min s, max $max s; per call $(awk -v a="$med" -v b="$BATCH" 'BEGIN { printf "%.1f ms", a / b * 1000 }')"
}

main "$@"
