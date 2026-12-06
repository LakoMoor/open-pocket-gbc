# Open Pocket Studio Rust port

The desktop port lives in [apps/studio-native](../apps/studio-native). It uses Rust 1.99, GPUI Fast 0.1.17, and serialport 4.10.1. Run `cargo run --locked` from the crate directory. The Connect UART button selects the Tang Nano UART, or pass `-- --port /dev/cu.usbserial-…` to select an explicit device.

| Electron behavior | Native implementation | Verification |
| --- | --- | --- |
| USB keyboard, serial log, and live HDMI and LCD | `serial.rs`, `protocol.rs`, `screen.rs`, Remote page | Synthetic framing cases and physical Tang Nano on Apple Silicon |
| Live PNG screenshots | `screen.rs`, Remote page | Decoded physical capture and verified HDMI PNG output. Save dialog still needs an end-to-end check. |
| Build local firmware and Full/Minimal FPGA profiles | `tools.rs`, Build and flash page | Firmware, Full and Minimal builds passed from the native entry point on macOS. Post-route system timing passed at 51.87 MHz (Full) and 45.79 MHz (Minimal) against 33.75 MHz. |
| Load local bitstream into SRAM | `tools.rs`, Build and flash page | Native loader wrote Full to SRAM. The board booted its installed firmware 1.9.1 and returned FPGA ID `4f470375`. |
| USB settings | `settings.rs`, Settings page | Read 30 options across all five pages on firmware 1.9.1 via the native UART client. Writing settings still needs an end-to-end check. |
| Persistent JTAG and UART installs, release and SD workflows | `install.rs`, `update.rs`, Build and flash page | Permanent programming is available behind a native confirmation dialog. Physical verification in this port used SRAM. |
| Live audio and WebM recording | `audio.rs`, `recording.rs`, Remote page | The physical UART test produced a 7.66 s WebM with 720 × 480 VP9 video and Opus audio. WebM recording uses FFmpeg. |
| Firmware sources and simulators | Firmware sources and Simulator pages | Both simulator modes booted the built 1.9.2 firmware, mounted the simulated 32 MiB SD card, and returned HDMI and LCD updates on macOS. Source editing opens in the configured editor. The firmware-only simulator reuses the project’s JavaScript model through Node.js. |

## UART reference

Feeding the 377,441-byte Tang Nano capture into the existing parser in `docs/web/protocol.mjs` yielded 38 completed frames and a final 160 × 144 little-endian framebuffer with SHA-256 `46568c45d248f8b0d4bcbfe022fba11e2cd4485ec67f7a8d0bacd59e5ec8c2ba`. The native decoder reproduced both values. Its separate live check received 57 frames in eight seconds at 2,000,000 baud and a fresh `#HELLO 1.9.1 4f470005` after switching to 115,200 baud. The measured rate near the end of that test was 7.7 frames per second.

To replay another recording, run `open-pocket-studio --decode <capture.bin> <output-prefix>`. The command saves raw pixels in `<output-prefix>.raw` and the composited HDMI image in `<output-prefix>.png`. To test the actual link, run `open-pocket-studio --port <device> --capture-check <output-prefix>`.
