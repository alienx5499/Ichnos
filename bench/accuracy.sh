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

# Section 4: the findings ichnos reports for each committed fixture, next to
# the demo program's own summary line that the trace carries (user event 2).
#
#   ./accuracy.sh
set -euo pipefail
source "$(dirname "$0")/lib.sh"

usage() {
    cat <<EOF
accuracy.sh runs ichnos report --format json on every fixtures/inversion-*.kev
and writes one row per fixture to raw/accuracy.csv: mutex inversions, IPC
inversions, semaphore stalls, deadline misses, and the demo's summary line.
Needs jq.

  accuracy.sh          run it
  accuracy.sh --help   show this text (-h works too)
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
            printf 'accuracy: cannot use %s (see accuracy.sh --help)\n' "'$*'" >&2
            return 2
            ;;
    esac
    command -v jq >/dev/null || { echo "accuracy: jq is needed" >&2; return 2; }
    local f name
    echo "fixture,mutex_inversions,ipc_inversions,sem_stalls,ichnos_deadline_misses,demo_summary" >"$RAW/accuracy.csv"
    for f in "$REPO"/fixtures/inversion-*.kev; do
        name=$(basename "$f" .kev)
        "$ICHNOS" report --format json "$f" >"$RAW/accuracy-$name.json"
        jq -r --arg n "$(basename "$f")" '[$n, (.inversions | length), ((.ipc_inversions // []) | length),
            ((.sem_stalls // []) | length), (.markers.deadline_misses // "none"), (.run_summary // "none")] | @csv' \
            "$RAW/accuracy-$name.json" >>"$RAW/accuracy.csv"
    done
    cat "$RAW/accuracy.csv"
}

main "$@"
