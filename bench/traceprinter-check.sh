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

# Section 1 check: can the SDP traceprinter run on this machine at all?
# It ships as a Linux x86-64 host tool, so on macOS it is expected to fail.
#
#   ./traceprinter-check.sh
set -euo pipefail
source "$(dirname "$0")/lib.sh"

usage() {
    cat <<EOF
traceprinter-check.sh looks for traceprinter on PATH or under \$HOME/qnx800,
tries to run it, and writes what happened to raw/traceprinter-check.txt.

  traceprinter-check.sh          run it
  traceprinter-check.sh --help   show this text (-h works too)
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
            printf 'traceprinter-check: cannot use %s (see traceprinter-check.sh --help)\n' "'$*'" >&2
            return 2
            ;;
    esac
    local tp rc=0
    tp=$(command -v traceprinter || find "$HOME/qnx800" -name traceprinter -path '*host*' 2>/dev/null | head -1 || true)
    {
        echo "QNX_HOST=${QNX_HOST:-<unset>}"
        echo "uname: $(uname -sm)"
        echo "traceprinter: ${tp:-not found}"
        if [ -n "$tp" ]; then
            file "$tp"
            "$tp" --help >"$RAW/traceprinter-run.txt" 2>&1 || rc=$?
            echo "exit $rc (see raw/traceprinter-run.txt)"
        fi
    } | tee "$RAW/traceprinter-check.txt"
}

main "$@"
