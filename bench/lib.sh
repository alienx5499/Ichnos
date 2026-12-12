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

# Shared helpers for the bench scripts: run a command under /usr/bin/time -l,
# keep every raw output, and print median, min and max over the runs.
# Sourced, not run. macOS /usr/bin/time only.
# shellcheck disable=SC2034 # used by the scripts that source this file
BENCH_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
REPO=$(cd "$BENCH_DIR/.." && pwd)
RAW=$BENCH_DIR/raw
ICHNOS=$REPO/target/release/ichnos
LOADALL=$REPO/target/release/kev-loadall
SYNTH=$REPO/target/release/kev-synth
RUNS=${RUNS:-5}
mkdir -p "$RAW"

# measure <label> <command...>: one discarded warm-up run, then RUNS timed
# runs. Rows go to raw/<label>.csv as run,real_s,peak_rss_bytes,exit.
measure() {
    local label=$1
    shift
    local csv=$RAW/$label.csv
    "$@" >/dev/null 2>&1 || true # warm-up: puts the file in the page cache
    echo "run,real_s,peak_rss_bytes,exit" >"$csv"
    local i rc
    for ((i = 1; i <= RUNS; i++)); do
        rc=0
        /usr/bin/time -l -o "$RAW/$label.$i.time" "$@" >"$RAW/$label.$i.out" 2>/dev/null || rc=$?
        awk -v run="$i" -v rc="$rc" '
            / real / { real = $1 }
            /maximum resident set size/ { rss = $1 }
            END { print run "," real "," rss "," rc }' "$RAW/$label.$i.time" >>"$csv"
    done
}

# stat_col <csv> <column>: prints "median min max" of a numeric column.
stat_col() {
    tail -n +2 "$1" | cut -d, -f"$2" | sort -n | awk '
        { v[NR] = $1 }
        END {
            m = (NR % 2) ? v[(NR + 1) / 2] : (v[NR / 2] + v[NR / 2 + 1]) / 2
            print m, v[1], v[NR]
        }'
}
