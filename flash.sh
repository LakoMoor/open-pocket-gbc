#!/usr/bin/env bash
# Program the Tang Nano 20K with openFPGALoader.
#   ./flash.sh sram          load bitstream into FPGA SRAM (lost on power off)
#   ./flash.sh flash         write bitstream to SPI flash (boots on power up)
#   ./flash.sh fw            write the menu firmware (fw/build/fw.bin) at 0x100000
#   ./flash.sh games [img]   write the game image (default build/games.bin) at 0x200000
set -euo pipefail
cd "$(dirname "$0")"
source tools/toolchain.sh
require_tool openFPGALoader

FS=${BITSTREAM:-${OUT_DIR:-build/gbc_top}/gbc_top.fs}
FW=${FIRMWARE:-fw/build/fw.bin}

require_file() {
  if [ ! -s "$1" ]; then printf 'Missing or empty file: %s\n' "$1" >&2; exit 1; fi
}

if [ -n "${JTAG_FREQ:-}" ]; then
  case "$JTAG_FREQ" in
    *[!0-9]*) echo "JTAG_FREQ must be a positive number of Hz" >&2; exit 1 ;;
  esac
  if ! [ "$JTAG_FREQ" -gt 0 ]; then echo "JTAG_FREQ must be positive" >&2; exit 1; fi
fi
loader() {
  if [ -n "${JTAG_FREQ:-}" ]; then set -- --freq "$JTAG_FREQ" "$@"; fi
  openFPGALoader -b tangnano20k "$@"
}

case "${1:-sram}" in
  detect) loader --detect ;;
  sram)   require_file "$FS"; loader "$FS" ;;
  flash)  require_file "$FS"; loader -f --verify "$FS" ;;
  fw)     require_file "$FW"; loader -f --verify -o 0x100000 --file-type bin "$FW" ;;
  all)
    require_file "$FS"
    require_file "$FW"
    loader -f --verify "$FS"
    loader -f --verify -o 0x100000 --file-type bin "$FW"
    ;;
  games)
    games=${2:-build/games.bin}
    require_file "$games"
    loader -f --verify -o 0x200000 --file-type bin "$games"
    ;;
  *) echo "usage: $0 detect|sram|flash|fw|all|games [img]"; exit 1 ;;
esac
