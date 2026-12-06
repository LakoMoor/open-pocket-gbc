# Building and flashing

## Toolchain

Only open-source tools are used. Use the same OSS CAD Suite and xPack releases as CI when working on macOS, Windows, or Linux.

| Tool | Version | Used for |
|---|---|---|
| [OSS CAD Suite](https://github.com/YosysHQ/oss-cad-suite-build) | 2026-10-17 | yosys 0.70 + [yosys-slang](https://github.com/povik/yosys-slang), nextpnr-himbaechel 0.11, Apicula `gowin_pack`, openFPGALoader 1.1.1 |
| [GHDL](https://github.com/ghdl/ghdl) | 6.0.0 | only to regenerate `rtl/gen/*.v` from the VHDL parts (T80 CPU, APU) |
| Python 3 + `pyserial` | 3.13 / 3.5 | game image tool, OSD ROM generator, USB remote |
| ffmpeg | any recent | only for `grab.sh` / `tools/record.py` (capture card) |

The scripts look for OSS CAD Suite in `build/toolchain/oss-cad-suite`, `~/oss-cad-suite`, `/opt/oss-cad-suite`, the existing Windows tool directory, or `PATH`. Override it with `TOOLS=/path/to/oss-cad-suite`. Use `RVGCC=/path/to/xpack-riscv-none-elf-gcc` for a custom compiler directory.

### macOS (Apple Silicon and Intel)

1. Download the matching macOS archive for OSS CAD Suite and xPack RISC-V GCC. Choose **arm64** on Apple Silicon and **x64** on Intel. Extract both archives into `build/toolchain/` in this checkout, keeping their directory names.
2. Build the menu and Full 480p bitstream, then detect the board and load the bitstream temporarily.

   ```sh
   bash fw/build.sh
   bash build.sh gbc_top
   bash flash.sh detect
   bash flash.sh sram
   ```

3. Use `bash flash.sh all` for a persistent install of the matching bitstream and menu firmware. This writes the bitstream and firmware partitions and verifies both. For USB control, create a Python environment, then launch the interactive remote.

   ```sh
   python3 -m venv build/serial-venv
   build/serial-venv/bin/python -m pip install pyserial
   build/serial-venv/bin/python tools/remote.py
   ```

The checked-in CPU and APU netlists are enough for a normal build. To regenerate them on macOS, point `GHDL` at a working GHDL executable, for example `GHDL=/path/to/ghdl/bin/ghdl bash tools/gen_vhdl.sh`. The standalone GHDL 6.1.0 macOS build works if the OSS CAD Suite copy fails to start with a duplicate `LC_RPATH` error.

The Tang Nano exposes two FTDI interfaces. The remote selects the second `/dev/cu.usbserial-…` port, the one whose name ends in `1` on the tested board. Use `--port` to choose another. JTAG and serial use separate interfaces. If the FPGA ID is unstable, try `JTAG_FREQ=1000000 ./flash.sh detect` and use the same setting for the next programming command.

On macOS, download **OpenPocketStudio-native** for your processor from the project’s release. Open **Build and flash → Select checkout** and choose the project root. **Build firmware**, **Build Full FPGA**, and **Build Minimal FPGA** use the checkout’s build scripts. **Try .fs in SRAM** loads the bitstream until power off. **Update firmware and FPGA** writes the selected local or release images to SPI flash after confirmation. The native app also prepares SD update files.

Open **Remote** and start live capture for 2 Mbaud UART video. **Record WebM** requires FFmpeg with VP9 and Opus support. The **Simulator** tab can run the RTL simulator built by Verilator or the firmware-only model using Node.js. **Firmware sources** opens files in your configured editor and can build and run the firmware.

For builds launched from Finder, Studio looks for tools in the checkout, `/opt/homebrew/bin` and `/usr/local/bin`. For an HDMI capture card, install FFmpeg and allow camera access for the app running FFmpeg when macOS prompts. Use `--device INDEX` with `tools/record.py` or the third argument of `grab.sh` to select an AVFoundation video input.

The **FPGA profile** selector controls which checkout bitstream Studio builds or installs. Both profiles include input movies. **Full** uses HDMI at 480p. **Minimal** uses the LCD and includes instant saves and rewind. It requires a working GHDL executable.

When using **Install → Files…**, select a `.fs` bitstream to try it in SRAM. Enable **Use 1 MHz JTAG** if a JTAG operation has trouble identifying the board.

### Windows: USB driver for openFPGALoader

The on-board debugger ("20K's FRIEND", 0403:6010) needs the WinUSB driver on **interface 0**:

1. Start [Zadig](https://zadig.akeo.ie/), then *Options → List All Devices*.
2. Select **20K's FRIEND (Interface 0)** and install **WinUSB**.

Interface 1 stays a serial port (COM*n*). It is used by the [USB remote](remote.md).

## Build

### Automatic complete releases

`.github/workflows/release.yml` builds and publishes from `main` on firmware/RTL/app/web/release-script changes, or manually from **Actions → Build and publish release → Run workflow**. Firmware, Studio and Android must share a new `x.y.z` version. Existing tags for other commits are rejected instead of overwritten. Only the final publication job has repository write permission.

GitHub-hosted runners build the firmware, Full and Minimal FPGA variants with passing final timing, APK, Windows/macOS/Linux Studio installers, web archive, timing reports and a SHA256/source manifest. Every job must succeed. Files are uploaded to a draft release, downloaded and checked before publication. Placement logs and successful build artifacts remain available in Actions when another job fails. No Codex, local PC, GitHub PAT or model quota is needed; the workflow uses `GITHUB_TOKEN`.

The workflow does not make failing RTL placeable by itself. FPGA attempts are bounded and failed/incomplete builds never become a published release. The local `release_worker.py` is an alternative, not a second publisher to run at the same time.

```sh
./build.sh gbc_top          # ~8 minutes; output: build/gbc_top/gbc_top.fs
```

Set `OUT_DIR` to keep separate build variants, for example `OUT_DIR=build/gbc_top_1.9 ./build.sh gbc_top`. Each directory keeps its own synthesis, placement and packed bitstream; Full and Minimal builds no longer need to overwrite each other's output. Use `REUSE_SYNTH=1` with the same output directory, top, and feature defines to try another seed without repeating synthesis.

Full builds default to LUT4-only mapping. Use `GOWIN_WIDE_LUTS=1` to compare wide LUTs, or `GOWIN_WIDE_LUTS=0` to try LUT4-only mapping in a Minimal build. Use a fresh output directory when changing the mapping.

The flow:

1. `read_slang` reads all SystemVerilog/Verilog sources listed in `rtl/files.f`.
2. The GHDL netlists `rtl/gen/GBse.v` (CPU) and `rtl/gen/gbc_snd.v` (APU) are added with `read_verilog`.
3. `synth_gowin` synthesizes the design.
4. `nextpnr-himbaechel` places and routes it, using the pin file `rtl/board/tangnano20k.cst`, timing constraints for the selected video profile and a pre-pack placement script `place.py`.
5. `gowin_pack` writes the bitstream.

Utilization and Fmax are printed at the end. Logs are in `build/gbc_top/`.

### Build switches

Pass Verilog defines through `DEFS`, e.g. `DEFS="-D MENU_AT_BOOT -D VIDEO_720P" ./build.sh gbc_top`.

| Define | Effect |
|---|---|
| `VIDEO_720P` | 1280×720p60 output (GB 5×), 371.25 MHz TMDS. Noisy on this board while the core runs; 480p is the default. |
| `ALL_MAPPERS` | Enables MBC6/MBC7/MMM01/camera/TAMA5/Rocket/Sachen/MegaDuck. Probably does not fit. |
| `MENU_AT_BOOT` | The menu is open after power-up. Useful without a controller. |
| `BOOT_GAME1` | Boot the second game of the image instead of the first. |
| `DEBUG_SQUARES` | 32 status bits shown as squares at the top left of the HDMI picture. |
| `HDMI_PATTERN` | Test pattern instead of the game picture. |
| `NO_CORE` | Build without the Game Boy core (video/SDRAM bring-up). |
| `INPUT_MOVIES` | Frame-aligned input recordings and replay for 32 KiB ROM-only games. The menu saves movies to SD. |
| `SAVESTATES` | Experimental instant save, restore and rewind. Requires GHDL to synthesize the snapshot controller. |
| `CUSTOM_DMG_PALETTE` | Add support for four custom RGB555 shades from `Palette.opal` on SD. |
| `I2S_AUDIO` | Output stereo I2S (16-bit samples, 32-bit slots, approximately 48 kHz) on the DualShock pins. Use GPIO buttons or USB controls with this build. BCLK is pin 17, WS pin 18, DATA pin 20. Use a 3.3 V-compatible DAC that accepts I2S without MCLK. |
| `MINIMAL` | The low-power bitstream (`opgbc_fpga_min.bin` in the releases): no HDMI and no PLL for it, no LEDs, link port, printer, Bluetooth, cartridge port or USB audio. Only the LCD, the speaker, the buttons and DualShock, SD and the USB remote stay. Build with `DEFS="-D MINIMAL" ./build.sh gbc_top` to select constraints without HDMI clocks. |
| `SCR_ENGINE` | Hardware encoder for the live screen (`rtl/sys/scr_engine.sv`). Experimental. This stream mode carries video without UART audio. |
| `NO_CART_PORT` | Leaves out the cartridge flash / original-cartridge reader port. |
| `HDMI_MIN_INFOFRAMES` | Only the AVI InfoFrame on HDMI (no SPD or audio InfoFrame). |

The following command builds the Minimal profile with input movies, instant saves and rewind.

```sh
DEFS="-D MINIMAL -D INPUT_MOVIES -D SAVESTATES" OUT_DIR=build/minimal-states ./build.sh gbc_top
```

Set `GHDL` to the standalone executable if the copy in the macOS CAD suite fails to start. Instant saves and rewind use volatile SDRAM. Input movies are stored on the SD card, and conventional cartridge saves follow the normal save path.

### Regenerating generated files

| File | Command | When |
|---|---|---|
| `rtl/gen/GBse.v`, `rtl/gen/gbc_snd.v`, `rtl/gen/ghdl_stubs.v` | `tools/gen_vhdl.sh` | after changing the VHDL in `rtl/gb/` |
| menu icons in `rtl/video/font8x8.hex`, `fw/src/glyphs.h` | `python tools/make_font_icons.py` | after changing the icons |
| mapper wired-OR rewrite | `tools/fix_mappers.py` | only when re-importing MiSTer mappers |

## Menu firmware

```sh
bash fw/build.sh            # -> fw/build/fw.bin (u32 length + code)
```

Needs the xPack RISC-V GCC (`riscv-none-elf-gcc`; the path is set in `fw/build.sh`). The code is RV32E, `-Os`, linked at 0x780000. `fw/fatfs/` is FatFs R0.16 with long names and exFAT. The boot ROM source is `fw/boot/boot.S`; `fw/boot/make.sh` regenerates `rtl/sys/bootrom.vh` from it.

**Simulation:** `sim/build_iosys_tb.sh` builds a Verilator bench of `iosys` with the real firmware, a SPI flash model holding `fw/build/fw.bin` and `build/games.bin`, an SDRAM model and a UART decoder. `build/viosys/Viosys.exe 1500 script.txt` prints the firmware log and the OSD as text; script lines are `<ms> <inputs hex>`.

**Firmware log:** the firmware prints to the board's USB-UART (115200). `tools/remote.py` shows it while it sends buttons; `tools/fwlog.py` only listens.

## Flashing

```sh
bash flash.sh detect         # identify the FPGA over JTAG
./flash.sh sram             # load into FPGA SRAM: lost on power-off, fastest for testing
./flash.sh flash            # write the bitstream to the SPI flash (offset 0) and verify
./flash.sh fw               # write the menu firmware at 0x100000
./flash.sh all              # bitstream + firmware
./flash.sh games [img]      # write a game image (default build/games.bin) at 0x200000
```

`OUT_DIR` selects a build directory for both build and flash. Set `BITSTREAM` or `FIRMWARE` to use a specific file.

## Game image

```sh
python tools/make_games.py build/games.bin games/ucity.gbc=uCity games/libbet.gb "my game.gb=My Game"
./flash.sh games
```

- **Capacity:** up to 15 ROMs. The name is optional; without one, the title from the ROM header is used (max 24 characters).
- **ROM size:** up to about 6 MB per ROM. The SDRAM holds ROM at 0, cart RAM at 6 MB and the framebuffer at 7 MB.

Apply an IPS or BPS patch on your PC, then use the patched ROM on SD or in the flash catalog:

```sh
python3 tools/rom_patch.py original.gb translation.bps translated.gb
python3 tools/make_games.py build/games.bin translated.gb
```

Build the diagnostic ROM with RGBDS to listen to pulse 1, pulse 2, wave and noise in sequence. Use the same ROM on the Tang Nano and a reference Game Boy for audio capture.

```sh
mkdir -p build/diagnostics
rgbasm -o build/diagnostics/apu_test.o tools/apu_test.asm
rgblink -o build/diagnostics/apu_test.gb build/diagnostics/apu_test.o
rgbfix -p 0 -v -t "POCKET APU TEST" build/diagnostics/apu_test.gb
```

Capture one complete cycle from each device as a 16-bit PCM WAV. For example, extract the audio of an existing capture with `ffmpeg -i capture.mkv -c:a pcm_s16le capture.wav`. Report per-tone RMS, peak level, and the estimated pitch of the three tonal channels:

```sh
python3 tools/compare_apu.py game-boy.wav tang.wav --game-boy-start 0.5 --tang-start 0.8
```

Set each start time to the onset of the first pulse. Keep capture gain fixed across the two recordings when comparing levels.

At power-up the last played game starts (or the menu, see System → Start-up). Games are picked in *Menu → Library → Internal Flash*; SD card games in *Library → SD Card*.

Flash layout (8 MB on-board flash):

| Offset | Content |
|---|---|
| `0x000000` | bitstream (about 0.9 MB) |
| `0x100000` | menu firmware: u32 length, then the code |
| `0x200000` | 4 KB directory: `"GBCP"`, count, then 32-byte entries `{name[24], offset, size}` (little endian) |
| `0x201000` | ROMs, each aligned to 4 KB, up to 0x600000 |
| `0x600000` | save slots for flash games: 15 × 0x22000 (header sector + up to 128 KB) |
| `0x7FF000` | settings |
