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

# Sections 1 to 3: ichnos report against the load-everything baseline on
# traces of 256M to 2G, cut from fixtures/inversion-bad.kev by kev-synth in
# whole repeats, so every cut is on an event boundary.
#
#   TRACE_DIR=/tmp/ichnos-bench ./speed-memory.sh
#   RUNS=2 TRACE_DIR=/tmp/ichnos-bench ./speed-memory.sh   # quick check
set -euo pipefail
source "$(dirname "$0")/lib.sh"

usage() {
    cat <<EOF
speed-memory.sh times ichnos report and kev-loadall on 256M, 512M, 1G and 2G
traces, RUNS times each after one warm-up, and writes raw/report-<size>.csv and
raw/loadall-<size>.csv. Missing traces are generated with kev-synth.

  speed-memory.sh          run the benchmark
  speed-memory.sh --help   show this text (-h works too)

Settings read from the environment, with their defaults:
  TRACE_DIR   folder for the generated traces, outside the repo   (required)
  RUNS        timed runs per size and tool   (5)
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
            printf 'speed-memory: cannot use %s (see speed-memory.sh --help)\n' "'$*'" >&2
            return 2
            ;;
    esac
    : "${TRACE_DIR:?set TRACE_DIR to a folder outside the repo for generated traces}"
    mkdir -p "$TRACE_DIR"
    local size tool trace
    for size in 256M 512M 1G 2G; do
        trace=$TRACE_DIR/synth-$size.kev
        [ -f "$trace" ] || "$SYNTH" "$REPO/fixtures/inversion-bad.kev" "$size" "$trace" >/dev/null
        measure "report-$size" "$ICHNOS" report "$trace"
        measure "loadall-$size" "$LOADALL" "$trace"
    done
    for size in 256M 512M 1G 2G; do
        for tool in report loadall; do
            echo "$tool $size wall s: $(stat_col "$RAW/$tool-$size.csv" 2)  peak RSS bytes: $(stat_col "$RAW/$tool-$size.csv" 3)"
        done
    done
}

main "$@"
