#!/usr/bin/env bash
# Grab one frame: ./grab.sh out.png [delay_s] [capture device]
set -euo pipefail
if [ "$#" -lt 1 ]; then echo "usage: $0 out.png [delay_s] [device]" >&2; exit 1; fi
repo=$(cd "$(dirname "$0")" && pwd)
args=("$1" --frame "${2:-1.5}")
if [ "$#" -ge 3 ]; then args+=(--device "$3"); fi
PY=${PY:-python3}
command -v "$PY" >/dev/null || PY=python
"$PY" "$repo/tools/record.py" "${args[@]}"
