#!/bin/bash
set -euo pipefail

if [[ $# -ne 1 || ! "$1" =~ ^triterm-v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]; then
    printf '%s\n' 'Expected a stable release tag: triterm-vMAJOR.MINOR.PATCH (no leading zeros or suffix).' >&2
    exit 1
fi

printf '%s\n' "${1#triterm-v}"
