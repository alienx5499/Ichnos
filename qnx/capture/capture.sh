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

# Captures fixtures/inversion-{bad,fixed,sem,ipc-bad,ipc-fixed}.kev:
# builds ichnos-demo in the QNX container, builds a QEMU image that runs it
# under tracelogger at boot, boots it on the host and pulls each trace off the
# serial console, gzipped and base64 encoded. Safe to re-run; everything
# generated goes in vm/.
#
# With --runs N it instead runs bad and fixed N times each in one boot, writes
# the traces to out/ (not committed) and prints the spread of the workload's
# own summary numbers. A RUN_KINDS case named stock-<load> (net, disk, cpu or
# mixed) leaves the demo out and records stock QNX tools under that load instead.
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
WORKLOAD="$REPO/qnx/workload"
VM=${CAPTURE_VM:-$HERE/vm}
OUT=${CAPTURE_OUT:-$HERE/out}
FIXTURES="$REPO/fixtures"
CONSOLE="$VM/console.log"
CONTAINER=${QNX_CONTAINER:-qnx-build}
SDP=${QNX_SDP:-$HOME/qnx800}
# With --runs, RUN_KINDS picks the cases to repeat (e.g. "ipc-bad" or "sem").
read -r -a MODES <<<"${RUN_KINDS:-bad fixed}"
RUNS=0

log() { printf '==> %s\n' "$*"; }
fail() { printf 'capture: %s\n' "$*" >&2; exit 1; }

usage() {
    cat <<EOF
capture.sh records ichnos traces from QNX 8.0 on QEMU. It compiles ichnos-demo
in the container, boots an image whose start-up script runs the demo under
tracelogger, and copies each trace back over the serial console.

  capture.sh             replace fixtures/inversion-<case>.kev
  capture.sh --runs N    repeat each RUN_KINDS case N times in one boot, into CAPTURE_OUT
  capture.sh --help      show this text (-h works too)

Settings read from the environment, with their defaults:
  QNX_SDP        where the SDP lives on this machine, inside \$HOME   (\$HOME/qnx800)
  QNX_CONTAINER  the running SDP container; it sees \$HOME at /home/\$USER   (qnx-build)
  CAPTURE_VM     scratch folder for the image   (qnx/capture/vm)
  CAPTURE_OUT    where --runs puts its traces   (qnx/capture/out)
  RUN_KINDS      bad, fixed, sem, ipc-bad, ipc-fixed; --runs also takes stock-net,
                 stock-disk, stock-cpu and stock-mixed   (bad fixed)
  CAPTURE_TAGS   fixtures to record when there is no --runs   (RUN_KINDS, sem, ipc-bad, ipc-fixed)
  BOOT_TIMEOUT   seconds before giving up on QEMU   (600, plus 120 per run, 300 per stock run)
  QEMU_SMP       CPUs in the guest   (2)
EOF
}

# The container mounts the host $HOME at /home/$USER.
container_path() {
    case "$1" in
        "$HOME"/*) printf '/home/%s%s' "$USER" "${1#"$HOME"}" ;;
        *) fail "$1 is outside \$HOME, so the container cannot see it" ;;
    esac
}

# Exits with a way out when there is no SDP at $SDP; otherwise sets SDP_IN_CONTAINER
# to the same folder as the container sees it.
check_sdp() {
    if [ ! -f "$SDP/qnxsdp-env.sh" ]; then
        printf '%s\n' "ERROR: no qnxsdp-env.sh in $SDP, so there is no QNX SDP 8.0 to build with." \
            "  Point QNX_SDP at your SDP folder (keep it inside \$HOME so the container sees it)," \
            "  or get the SDP from https://www.qnx.com/getqnx." >&2
        exit 1
    fi
    SDP_IN_CONTAINER=$(container_path "$SDP")
}

# Runs a script (stdin) in the container with the QNX SDP environment loaded.
# Scripts go over stdin because the container can see stale copies of edited files.
in_qnx() {
    { echo "QNX_SDP=$(printf %q "$SDP_IN_CONTAINER")"; echo "source \"\$QNX_SDP/qnxsdp-env.sh\" >/dev/null"; cat; } | docker exec -i "$CONTAINER" bash -s
}

# Trace tags in boot order: "bad fixed sem ipc-bad ipc-fixed" (or $CAPTURE_TAGS), or "bad-1 fixed-1 bad-2 ..." with --runs.
tags() {
    if [ "$RUNS" -eq 0 ]; then
        echo "${CAPTURE_TAGS:-${MODES[*]} sem ipc-bad ipc-fixed}"
        return
    fi
    local i mode
    for ((i = 1; i <= RUNS; i++)); do
        for mode in "${MODES[@]}"; do printf '%s-%d ' "$mode" "$i"; done
    done
}

# The demo's arguments and its marker label for tag $1 (sem runs --lock sem,
# ipc-bad and ipc-fixed run --lock ipc with that mode).
demo_args() {
    local base=${1%-[0-9]*}
    case "$base" in
        sem) echo "--lock sem" ;;
        ipc-*) echo "--lock ipc --mode ${base#ipc-}" ;;
        *) echo "--mode ${1%%-*}" ;;
    esac
}
run_label() {
    case "${1%-[0-9]*}" in
        sem) echo "lock=sem" ;;
        ipc-*) echo "lock=ipc" ;;
        *) echo "mode=${1%%-*}" ;;
    esac
}

# True when every case is a stock load, so the image needs no demo.
all_stock() {
    local mode
    for mode in "${MODES[@]}"; do [[ "$mode" == stock-* ]] || return 1; done
    [ "$RUNS" -gt 0 ]
}

# Boot-script lines for tag $1's stock load: about 5 s of tools that ship in the
# image, in the background so the caller's `wait` also covers them.
stock_load() {
    local load=${1%-[0-9]*}
    load=${load#stock-}
    local net='timeout 8 iperf3 -s -1 >/dev/null 2>&1 &
sleep 1
NET_PRIO timeout 6 iperf3 -c 127.0.0.1 -t 4 -P 2 >/dev/null 2>&1 &
timeout 4 ping -f 127.0.0.1 >/dev/null 2>&1 &'
    local disk='mkdir -p /tmp/stock
timeout 5 sh -c "while :; do head -c 1048576 /dev/zero >/tmp/stock/a; cp /tmp/stock/a /tmp/stock/b; tar cf /tmp/stock/t.tar -C /tmp/stock a b; sync; rm -f /tmp/stock/*; done" &
timeout 5 sh -c "while :; do find /system /data /proc/boot -type f >/dev/null 2>&1; done" &'
    local cpu='for i in 1 2 3 4; do timeout 5 sh -c "while :; do head -c 262144 /dev/urandom | gzip -9 | gunzip | sort | sha1sum >/dev/null; done" & done'
    case "$load" in
        net) echo "${net//NET_PRIO /}" ;;
        disk) echo "$disk" ;;
        cpu) echo "$cpu" ;;
        # Mixed runs the network client at priority 30, above every other load.
        mixed) printf '%s\n%s\n%s\n' "${net//NET_PRIO/on -p 30}" "$disk" "$cpu" ;;
        *) fail "unknown stock load $load" ;;
    esac
}

build_workload() {
    all_stock && return 0
    log "building ichnos-demo"
    in_qnx <<EOF
set -e
make -C '$(container_path "$WORKLOAD")'
EOF
}

write_snippets() {
    log "writing image snippets"
    mkdir -p "$VM/local/snippets"
    : >"$VM/local/snippets/data_files.custom"
    all_stock || printf '[perms=0755] ichnos-demo=%s\n' "$(container_path "$WORKLOAD/nto/aarch64/le/ichnos-demo")" \
        >"$VM/local/snippets/data_files.custom"
    {
        echo 'echo "---> ichnos capture"'
        # Let boot-time services settle so both modes run on a quiet system.
        echo "sleep 10"
        for tag in $(tags); do
            # A stock trace stays in RAM so the disk load neither fills nor feeds it.
            kev=/tmp/$tag.kev
            [[ "$tag" != stock-* ]] || kev=/dev/shmem/$tag.kev
            # Wide mode (-w) keeps event arguments such as thread priorities. -n 0
            # lifts the buffer cap and -s 8 outlasts the run, so the end marker is in.
            # The committed bad, fixed and sem fixtures predate -n 0 (tracelogger -w -s 6).
            echo "tracelogger -w -n 0 -s 8 -f $kev &"
            echo "sleep 1"
            if [[ "$tag" == stock-* ]]; then
                stock_load "$tag"
                echo "wait"
                echo "rm -rf /tmp/stock"
            else
                echo "/data/ichnos-demo $(demo_args "$tag")"
                echo "wait"
            fi
            echo "echo ===ICHNOS-KEV-BEGIN-$tag==="
            # gzip cuts the serial transfer, the slowest step on busy traces.
            echo "gzip -c $kev | base64"
            echo "echo ===ICHNOS-KEV-END-$tag==="
            echo "rm $kev"
        done
        echo 'echo ===ICHNOS-DONE==='
    } >"$VM/local/snippets/post_start.custom"
}

build_image() {
    log "building QEMU image (mkqnximage)"
    in_qnx <<EOF
set -e
cd '$(container_path "$VM")'
mkqnximage --type=qemu --arch=aarch64le --ssh-ident=none --noprompt --clean >mkqnximage.log 2>&1 \
    || { tail -30 mkqnximage.log; exit 1; }
EOF
    [ -s "$VM/output/ifs.bin" ] || fail "mkqnximage produced no ifs.bin (see $VM/mkqnximage.log)"
}

boot_and_wait() {
    log "booting QEMU (timeout ${BOOT_TIMEOUT}s)"
    : >"$CONSOLE"
    (cd "$VM" && exec qemu-system-aarch64 -machine virt-8.2 -cpu cortex-a710 -smp "${QEMU_SMP:-2}" -m 1G \
        -drive file=output/disk-qemu.vmdk,if=none,id=drv0 -device virtio-blk-device,drive=drv0 \
        -netdev user,id=net0 -device virtio-net-device,netdev=net0 \
        -object rng-random,filename=/dev/urandom,id=rng0 -device virtio-rng-device,rng=rng0 \
        -kernel output/ifs.bin -nographic) </dev/null >"$CONSOLE" 2>&1 &
    local qemu_pid=$! waited=0
    trap 'kill "$qemu_pid" 2>/dev/null || true' EXIT
    until grep -q '===ICHNOS-DONE===' "$CONSOLE"; do
        kill -0 "$qemu_pid" 2>/dev/null || fail "QEMU exited early (see $CONSOLE)"
        [ "$waited" -lt "$BOOT_TIMEOUT" ] || fail "timed out after ${BOOT_TIMEOUT}s (see $CONSOLE)"
        sleep 2
        waited=$((waited + 2))
    done
    kill "$qemu_pid" 2>/dev/null || true
    wait "$qemu_pid" 2>/dev/null || true
    trap - EXIT
    grep -a '^ichnos-demo ' "$CONSOLE" | tr -d '\r' || true
}

# Decodes the trace tagged $1 from the console into file $2.
extract_trace() {
    local tag=$1 dest=$2
    tr -d '\r' <"$CONSOLE" \
        | sed -n "/^===ICHNOS-KEV-BEGIN-$tag===\$/,/^===ICHNOS-KEV-END-$tag===\$/p" \
        | sed '1d;$d' | base64 --decode | gunzip >"$dest.tmp"
    [ -s "$dest.tmp" ] || fail "no trace for $tag in $CONSOLE"
    mv "$dest.tmp" "$dest"
}

# Checks trace $1 parses with the SDP's host traceprinter and holds tag $2's markers.
verify_trace() {
    local kev label
    kev=$(container_path "$1")
    label=$(run_label "$2")
    in_qnx <<EOF
set -e
out=\$(traceprinter -f '$kev')
lines=\$(printf '%s\n' "\$out" | wc -l)
case '$2' in stock-*)
    echo "    $(basename "$1"): \$lines traceprinter lines"
    [ "\$lines" -gt 100 ]; exit ;;
esac
starts=\$(printf '%s\n' "\$out" | grep -c 'ichnos-demo $label period_us' || true)
ends=\$(printf '%s\n' "\$out" | grep -c 'ichnos-demo $label loops=' || true)
echo "    $(basename "$1"): \$lines traceprinter lines, run start markers=\$starts, run end markers=\$ends"
[ "\$lines" -gt 100 ] && [ "\$starts" -ge 1 ] && [ "\$ends" -ge 1 ]
EOF
}

# Prints "min / median / max" of summary field $2 over mode $1's runs.
spread() {
    local mode=$1 field=$2
    grep "^ichnos-demo mode=$mode " "$OUT/summary.txt" \
        | sed -n "s/.* $field=\([0-9]*\).*/\1/p" | sort -n \
        | awk '{ v[NR] = $1 } END {
            if (NR == 0) exit 1
            m = NR % 2 ? v[(NR + 1) / 2] : (v[NR / 2] + v[NR / 2 + 1]) / 2
            printf "%s / %s / %s\n", v[1], m, v[NR] }'
}

summarise_runs() {
    grep -a '^ichnos-demo mode=.* loops=' "$CONSOLE" | tr -d '\r' >"$OUT/summary.txt"
    local mode count
    for mode in "${MODES[@]}"; do
        count=$(grep -c "^ichnos-demo mode=$mode " "$OUT/summary.txt" || true)
        [ "$count" -eq "$RUNS" ] || fail "expected $RUNS $mode summaries, found $count"
    done
    printf '\n%d runs of each mode, min / median / max\n\n' "$RUNS"
    printf '| | bad | fixed |\n|---|---|---|\n'
    printf '| max lock wait of high (us) | %s | %s |\n' \
        "$(spread bad max_lock_wait_us)" "$(spread fixed max_lock_wait_us)"
    printf '| deadline misses (of 300 loops) | %s | %s |\n' \
        "$(spread bad misses)" "$(spread fixed misses)"
    printf '| max response (us) | %s | %s |\n' \
        "$(spread bad max_response_us)" "$(spread fixed max_response_us)"
}

main() {
    case "$#:${1:-}" in
        2:--runs)
            RUNS=$2
            [[ "$RUNS" =~ ^[1-9][0-9]*$ ]] || fail "--runs needs a whole number above 0, not $RUNS"
            ;;
        1:-h | 1:--help)
            usage
            return 0
            ;;
        0:) ;;
        *) fail "cannot use '$*' (see capture.sh --help)" ;;
    esac
    # Each bad + fixed pair takes about 10 s of workload plus the serial transfer;
    # a stock run pulls tens of MB over the console and took about 3 min on QEMU.
    local per_run=120
    ! all_stock || per_run=300
    BOOT_TIMEOUT=${BOOT_TIMEOUT:-$((600 + RUNS * per_run))}
    command -v qemu-system-aarch64 >/dev/null || fail "qemu-system-aarch64 not found on the host"
    docker exec "$CONTAINER" true 2>/dev/null || fail "container $CONTAINER is not running"
    check_sdp
    mkdir -p "$VM" "$FIXTURES"
    build_workload
    write_snippets
    build_image
    boot_and_wait
    if [ "$RUNS" -gt 0 ]; then
        mkdir -p "$OUT"
        for tag in $(tags); do
            extract_trace "$tag" "$OUT/$tag.kev"
            verify_trace "$OUT/$tag.kev" "$tag" || fail "$OUT/$tag.kev failed verification"
        done
        # The bad/fixed spread table only reads the mutex summaries.
        [ "${MODES[*]}" != "bad fixed" ] || summarise_runs
        return 0
    fi
    for mode in $(tags); do
        extract_trace "$mode" "$FIXTURES/inversion-$mode.kev"
        verify_trace "$FIXTURES/inversion-$mode.kev" "$mode" || fail "inversion-$mode.kev failed verification"
        log "fixtures/inversion-$mode.kev: $(wc -c <"$FIXTURES/inversion-$mode.kev" | tr -d ' ') bytes"
    done
}

main "$@"
