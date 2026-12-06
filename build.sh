#!/usr/bin/env bash
# Open-source build: yosys (+slang SV frontend) -> nextpnr-himbaechel -> gowin_pack (Apicula)
# Usage: ./build.sh <top>        e.g. ./build.sh hdmi_test_top | ./build.sh gbc_top
set -euo pipefail
cd "$(dirname "$0")"
source tools/toolchain.sh
require_tool yosys
require_tool nextpnr-himbaechel
require_tool gowin_pack

TOP=${1:-gbc_top}
OUT=${OUT_DIR:-build/$TOP}
mkdir -p "$OUT"

minimal=0
if [[ " ${DEFS:-} " =~ [[:space:]](-D[[:space:]]*MINIMAL)([[:space:]]|=) ]]; then
    minimal=1
fi
savestates=0
if [[ " ${DEFS:-} " =~ [[:space:]](-D[[:space:]]*SAVESTATES)([[:space:]]|=) ]]; then
    savestates=1
fi

case "$TOP" in
  hdmi_test_top)
    SRCS="rtl/board/gowin_prims.v rtl/top/hdmi_test_top.sv rtl/board/pll_hdmi.v rtl/board/pll_gb.v rtl/sys/sdram_ctrl.sv rtl/hdmi/*.sv"
    ;;
  gbc_top)
    SRCS="$(cat rtl/files.f | sed 's/#.*//' | tr '\n' ' ')"
    ;;
  *) echo "unknown top $TOP"; exit 1;;
esac

if [ "${REUSE_SYNTH:-0}" = 1 ]; then
  if [ ! -s "$OUT/synth.json" ]; then
    printf 'No netlist to reuse in %s\n' "$OUT" >&2
    exit 1
  fi
  echo "== reusing $OUT/synth.json"
else
  echo "== yosys ($TOP)"
  # Keep Slang deterministic when mapping memories from the save-state profile.
  SL="--threads 1 --compat vcs --allow-use-before-declare --relax-enum-conversions --allow-merging-ansi-ports --allow-dup-initial-drivers --ignore-assertions"
  GHDL_NETLISTS=""
  LUT_MAP=""
  wide_luts=1
  # Full and the snapshot controller place more evenly without wide-LUT chains.
  if [ "$TOP" = gbc_top ] && { [ "$minimal" = 0 ] || [ "$savestates" = 1 ]; }; then wide_luts=0; fi
  if [ "${GOWIN_WIDE_LUTS:-$wide_luts}" = 0 ]; then LUT_MAP="-nowidelut"; fi
  [ "$TOP" = gbc_top ] && GHDL_NETLISTS="read_verilog -overwrite rtl/gen/GBse.v rtl/gen/gbc_snd.v;"
  if [ "$TOP" = gbc_top ] && [ "$savestates" = 1 ]; then
    bash tools/gen_vhdl.sh --savestates "$OUT"
    GHDL_NETLISTS+=" read_verilog -overwrite \"$OUT/gb_savestates.v\";"
  fi
  yosys -q -l "$OUT/yosys.log" -m slang -p "
    read_slang $SL --top $TOP -D SYNTHESIS ${DEFS:-} -I rtl/gb -I rtl/sys $SRCS;
    $GHDL_NETLISTS
    hierarchy -top $TOP;
    synth_gowin $LUT_MAP -top $TOP -family gw2a -json $OUT/synth.json;
    tee -o $OUT/stat.txt stat
  "
fi

# The HDMI profile changes both pixel clocks. Keep the 720p constraints for
# the standalone HDMI test, which always uses the 74.25 MHz pixel clock.
sdc=rtl/board/clocks480.sdc
if [ "$TOP" = hdmi_test_top ] || [[ " ${DEFS:-} " =~ [[:space:]](-D[[:space:]]*VIDEO_720P)([[:space:]]|=) ]]; then
    sdc=rtl/board/clocks.sdc
elif [ "$minimal" = 1 ]; then
    sdc=rtl/board/clocks_min.sdc
fi

echo "== nextpnr"
# The design is close to full: when placement fails, try other placer seeds.
rm -f "$OUT/pnr.json"                       # never pack a stale placement
PLACED=0
placement_timeout=1024
if [ "$TOP" = gbc_top ] && [ "$minimal" = 0 ]; then placement_timeout=4096; fi
for SEED in ${SEEDS:-1 42 7 21 3 99 1234 5 13 77 256 8}; do
  if nextpnr-himbaechel -q -l "$OUT/nextpnr.log" --json "$OUT/synth.json" --write "$OUT/pnr.json"       --device GW2AR-LV18QN88C8/I7 --vopt family=GW2A-18C --vopt cst=rtl/board/tangnano20k.cst       ${PNR_OPTS---pre-pack rtl/board/place.py --sdc $sdc --vopt ioreg_in_iob} ${NEXTPNR_EXTRA---placer-heap-cell-placement-timeout $placement_timeout}       --timing-allow-fail --seed $SEED; then
    echo "placed with seed $SEED"; PLACED=1; break
  fi
  echo "seed $SEED failed"
done

[ "$PLACED" = 1 ] || { echo "placement failed with every seed"; exit 1; }

echo "== gowin_pack"
gowin_pack -d GW2A-18C ${PACK_EXTRA:---mspi_as_gpio} -o "$OUT/$TOP.fs" "$OUT/pnr.json"
ls -la "$OUT/$TOP.fs"
grep -E "Max frequency|Device utilisation|LUT4|DFF|BSRAM|ALU" "$OUT/nextpnr.log" | head -30 || true
