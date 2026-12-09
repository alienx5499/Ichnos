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

# Captures a repeat matrix on QEMU: every case in CASES runs RUNS times on
# each CPU count in CPUS, split into boots of at most BATCH runs and spread over
# LANES QEMU instances in parallel. Traces land in out/matrix/<case>-smp<N>/.
#
#   ./matrix.sh                      # 77 runs x 5 cases x 2 CPU counts = 770
#   RUNS=2 CPUS=2 ./matrix.sh        # smoke test
#   CASES="stock-net stock-disk stock-cpu stock-mixed" RUNS=13 BATCH=13 \
#     RESULTS=out/stock ./matrix.sh  # stock QNX tools under load, no demo
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
RUNS=${RUNS:-77}
BATCH=${BATCH:-39}
LANES=${LANES:-3}
read -r -a CPUS <<<"${CPUS:-2 4}"
read -r -a CASES <<<"${CASES:-bad fixed ipc-bad ipc-fixed sem}"
RESULTS=${RESULTS:-$HERE/out/matrix}
SDP=${QNX_SDP:-$HOME/qnx800}

log() { printf '[%s] %s\n' "$(date +%H:%M:%S)" "$*"; }

usage() {
    cat <<EOF
matrix.sh repeats capture.sh over a grid: each case in CASES, RUNS times, on each
CPU count in CPUS. It splits the runs into boots of up to BATCH and keeps LANES
QEMU instances busy at once. Each trace ends up as
RESULTS/<case>-smp<N>/<case>-<run>.kev.

  matrix.sh          run the grid
  matrix.sh --help   show this text (-h works too)

Settings read from the environment, with their defaults:
  RUNS           runs per case and CPU count   (77)
  BATCH          most runs one boot may hold   (39)
  LANES          QEMU instances side by side   (3)
  CPUS           CPU counts to try   (2 4)
  CASES          capture.sh cases to repeat   (bad fixed ipc-bad ipc-fixed sem)
  RESULTS        folder for the traces   (qnx/capture/out/matrix)
  QNX_SDP        where the SDP lives on this machine, inside \$HOME   (\$HOME/qnx800)
  QNX_CONTAINER  the SDP container that compiles the demo   (qnx-build)
Anything else is passed on to capture.sh; capture.sh --help lists it.
EOF
}

# One job per boot: "<case> <cpus> <first run index> <count>".
jobs() {
    local case cpus first count
    for cpus in "${CPUS[@]}"; do
        for case in "${CASES[@]}"; do
            for ((first = 1; first <= RUNS; first += BATCH)); do
                count=$((RUNS - first + 1 < BATCH ? RUNS - first + 1 : BATCH))
                echo "$case $cpus $first $count"
            done
        done
    done
}

# Runs one boot in lane $1 and files its traces under their global run numbers.
run_job() {
    local lane=$1 case=$2 cpus=$3 first=$4 count=$5 i
    local vm="$HERE/vm/lane-$lane" out="$HERE/out/lane-$lane"
    local dest="$RESULTS/$case-smp$cpus"
    rm -rf "$out" && mkdir -p "$vm" "$dest"
    CAPTURE_VM=$vm CAPTURE_OUT=$out RUN_KINDS=$case QEMU_SMP=$cpus \
        "$HERE/capture.sh" --runs "$count" >"$vm/job.log" 2>&1 \
        || { log "lane $lane: $case smp$cpus from $first FAILED (see $vm/job.log)"; return 1; }
    for ((i = 1; i <= count; i++)); do
        mv "$out/$case-$i.kev" "$dest/$case-$((first + i - 1)).kev"
    done
    log "lane $lane: $case smp$cpus runs $first-$((first + count - 1)) done"
}

lane() {
    local lane=$1 n=0 failed=0 job
    while read -r job; do
        # Round-robin: lane k takes jobs k, k+LANES, k+2*LANES, ...
        if ((n++ % LANES == lane - 1)); then
            # shellcheck disable=SC2086
            run_job "$lane" $job || failed=1
        fi
    done < <(jobs)
    return "$failed"
}

main() {
    case "$#:${1:-}" in
        0:) ;;
        1:-h | 1:--help)
            usage
            return 0
            ;;
        *)
            printf 'matrix: cannot use %s (see matrix.sh --help)\n' "'$*'" >&2
            exit 1
            ;;
    esac
    if [ ! -f "$SDP/qnxsdp-env.sh" ]; then
        printf '%s\n' "ERROR: no qnxsdp-env.sh in $SDP, so there is no QNX SDP 8.0 to build with." \
            "  Point QNX_SDP at your SDP folder (keep it inside \$HOME so the container sees it)," \
            "  or get the SDP from https://www.qnx.com/getqnx." >&2
        exit 1
    fi
    mkdir -p "$RESULTS"
    # Build the demo once so the lanes' own make calls find it up to date.
    docker exec -i "${QNX_CONTAINER:-qnx-build}" bash -s <<EOF
QNX_SDP='/home/$USER${SDP#"$HOME"}'
source "\$QNX_SDP/qnxsdp-env.sh" >/dev/null
make -C '/home/$USER${HERE#"$HOME"}/../workload'
EOF
    log "$(jobs | wc -l | tr -d ' ') boots over $LANES lanes into $RESULTS"
    local pids=() k status=0
    for ((k = 1; k <= LANES; k++)); do
        lane "$k" &
        pids+=($!)
    done
    for k in "${pids[@]}"; do wait "$k" || status=1; done
    log "all lanes finished (status $status)"
    return "$status"
}

main "$@"
