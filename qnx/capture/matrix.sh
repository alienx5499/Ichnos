#!/usr/bin/env bash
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

log() { printf '[%s] %s\n' "$(date +%H:%M:%S)" "$*"; }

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
    mkdir -p "$RESULTS"
    # Build the demo once so the lanes' own make calls find it up to date.
    docker exec -i "${QNX_CONTAINER:-qnx-build}" bash -s <<EOF
. ~/qnx800/qnxsdp-env.sh >/dev/null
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
