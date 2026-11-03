#!/usr/bin/env bash
# Captures fixtures/inversion-bad.kev and fixtures/inversion-fixed.kev:
# builds ichnos-demo in the QNX container, builds a QEMU image that runs it
# under tracelogger at boot, boots it on the host and pulls each trace off the
# serial console as base64. Safe to re-run; everything generated goes in vm/.
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
WORKLOAD="$REPO/qnx/workload"
VM="$HERE/vm"
FIXTURES="$REPO/fixtures"
CONSOLE="$VM/console.log"
CONTAINER=${QNX_CONTAINER:-qnx-build}
BOOT_TIMEOUT=${BOOT_TIMEOUT:-600}
MODES=(bad fixed)

log() { printf '==> %s\n' "$*"; }
fail() { printf 'capture: %s\n' "$*" >&2; exit 1; }

# The container mounts the host $HOME at /home/$USER.
container_path() {
    case "$1" in
        "$HOME"/*) printf '/home/%s%s' "$USER" "${1#"$HOME"}" ;;
        *) fail "$1 is outside \$HOME, so the container cannot see it" ;;
    esac
}

# Runs a script (stdin) in the container with the QNX SDP environment loaded.
# Scripts go over stdin because the container can see stale copies of edited files.
in_qnx() {
    { echo '. ~/qnx800/qnxsdp-env.sh >/dev/null'; cat; } | docker exec -i "$CONTAINER" bash -s
}

build_workload() {
    log "building ichnos-demo"
    in_qnx <<EOF
set -e
make -C '$(container_path "$WORKLOAD")'
EOF
}

write_snippets() {
    log "writing image snippets"
    mkdir -p "$VM/local/snippets"
    printf '[perms=0755] ichnos-demo=%s\n' "$(container_path "$WORKLOAD/build/ichnos-demo")" \
        >"$VM/local/snippets/data_files.custom"
    {
        echo 'echo "---> ichnos capture"'
        # Let boot-time services settle so both modes run on a quiet system.
        echo "sleep 10"
        for mode in "${MODES[@]}"; do
            # Wide mode (-w) keeps event arguments such as thread priorities.
            echo "tracelogger -w -s 6 -f /tmp/$mode.kev &"
            echo "sleep 1"
            echo "/data/ichnos-demo --mode $mode"
            echo "wait"
            echo "echo ===ICHNOS-KEV-BEGIN-$mode==="
            echo "base64 /tmp/$mode.kev"
            echo "echo ===ICHNOS-KEV-END-$mode==="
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
    (cd "$VM" && exec qemu-system-aarch64 -machine virt-8.2 -cpu cortex-a710 -smp 2 -m 1G \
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
    grep -a '^ichnos-demo mode=' "$CONSOLE" | tr -d '\r' || true
}

extract_trace() {
    local mode=$1 tmp="$FIXTURES/inversion-$1.kev.tmp"
    tr -d '\r' <"$CONSOLE" \
        | sed -n "/^===ICHNOS-KEV-BEGIN-$mode===\$/,/^===ICHNOS-KEV-END-$mode===\$/p" \
        | sed '1d;$d' | base64 --decode >"$tmp"
    [ -s "$tmp" ] || fail "no trace for mode $mode in $CONSOLE"
    mv "$tmp" "$FIXTURES/inversion-$mode.kev"
}

# Checks the trace parses with the SDP's host traceprinter and holds our events.
verify_trace() {
    local mode=$1 kev
    kev=$(container_path "$FIXTURES/inversion-$mode.kev")
    in_qnx <<EOF
set -e
out=\$(traceprinter -f '$kev')
lines=\$(printf '%s\n' "\$out" | wc -l)
starts=\$(printf '%s\n' "\$out" | grep -c 'ichnos-demo mode=$mode period_us' || true)
ends=\$(printf '%s\n' "\$out" | grep -c 'ichnos-demo mode=$mode loops=' || true)
echo "    $mode: \$lines traceprinter lines, run start markers=\$starts, run end markers=\$ends"
[ "\$lines" -gt 100 ] && [ "\$starts" -ge 1 ] && [ "\$ends" -ge 1 ]
EOF
}

main() {
    command -v qemu-system-aarch64 >/dev/null || fail "qemu-system-aarch64 not found on the host"
    docker exec "$CONTAINER" true 2>/dev/null || fail "container $CONTAINER is not running"
    mkdir -p "$VM" "$FIXTURES"
    build_workload
    write_snippets
    build_image
    boot_and_wait
    for mode in "${MODES[@]}"; do
        extract_trace "$mode"
        verify_trace "$mode" || fail "inversion-$mode.kev failed verification"
        log "fixtures/inversion-$mode.kev: $(wc -c <"$FIXTURES/inversion-$mode.kev" | tr -d ' ') bytes"
    done
}

main "$@"
