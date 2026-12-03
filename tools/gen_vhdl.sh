#!/usr/bin/env bash
# Convert the MiSTer VHDL CPU and APU to Verilog netlists with GHDL.
set -euo pipefail
cd "$(dirname "$0")/.."
source tools/toolchain.sh
G=${GHDL:-ghdl}
if [ -z "${GHDL:-}" ] && ! command -v "$G" >/dev/null && [ -x /e/tools/ghdl/bin/ghdl.exe ]; then
    G=/e/tools/ghdl/bin/ghdl.exe
fi
require_tool "$G"
PY=${PY:-python3}
command -v "$PY" >/dev/null || PY=python
require_tool "$PY"
mkdir -p build rtl/gen
W=$(mktemp -d build/ghdl.XXXXXX)
trap 'rm -rf "$W"' EXIT
options=(--std=08 -frelaxed -fsynopsys "--workdir=$W")
for f in bus_savestates.vhd reg_savestates.vhd T80/T80_Pack.vhd T80/T80_ALU.vhd T80/T80_MCode.vhd \
         T80/T80_Reg.vhd T80/T80.vhd T80/GBse.vhd gbc_snd.vhd; do
    "$G" -a "${options[@]}" "rtl/gb/$f"
done
"$G" synth "${options[@]}" --out=verilog GBse > "$W/GBse.v"
"$G" synth "${options[@]}" --out=verilog gbc_snd > "$W/gbc_snd.v"
"$PY" -I tools/mkstub.py "$W/ghdl_stubs.v" "$W/GBse.v:GBse" "$W/gbc_snd.v:gbc_snd"
mv "$W/GBse.v" "$W/gbc_snd.v" "$W/ghdl_stubs.v" rtl/gen/
echo "GHDL netlists regenerated"
