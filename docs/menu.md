# Menu

Open the menu with **Select + Start**, board button **S1**, or `m` in the remote. The game pauses, the picture dims and audio is muted. **START** or **B** on the main page returns to the game.

![menu navigation](img/menu.gif)

The menu is drawn by the firmware in `fw/src/main.c` on a 42 × 24 cell OSD (16 × 20 px cells with a colour per cell) and, in a compact 16 × 12 form, on the SPI LCD. Every theme has its own LCD layout. A selected label that doesn't fit scrolls like a ticker.

| Main page | Display | Audio | Info |
|---|---|---|---|
| ![main](img/menu_main.png) | ![display](img/menu_display.png) | ![audio](img/menu_audio.png) | ![info](img/menu_info.png) |

## Themes

System → Theme switches the look of the HDMI menu and the SPI LCD:

![LCD themes](img/lcd_themes.png)
*The SPI LCD in Ozone, XMB, Pocket, Game Boy, iPod, BIOS and Terminal*

| Theme | Layout | Navigation |
|---|---|---|
| **Ozone** (default, after RetroArch / Switch) | sidebar with categories on the left, the page on the right | up / down picks a category, right or A opens it, B or left goes back |
| **XMB** (after the PS3 / PSP) | category icons in a row, the page below the selected one, a blue wave | left / right picks a category, down or A opens it, B goes back |
| **Game Boy** | the four DMG greens, a framed screen, upper case | one list per page |
| **Pocket** | full-screen list with a white rounded bar | one list per page |
| **iPod** | grey title bar, white list, square blue bar, chevrons | one list per page |
| **BIOS** | Award-style blue setup screen, red bar, yellow `[values]`, Item Help column | one list per page |
| **Terminal** | green phosphor shell: the page as `ls`, the path as a prompt, block cursor | one list per page |
| **Analogue OS** (after the Analogue Pocket) | big airy list without icons, white pill, drawn over the dimmed game; breadcrumb and position at the bottom | one list per page |

## Home screen

![home screen](img/home_screen.png)

With no game loaded the core runs a built-in ROM (`fw/home`, embedded in the firmware). A synthwave intro plays: the sky fades in, the sun rises, and the OPEN POCKET logo drops in with a wobble. A chiptune loops on all four channels. The menu opens over it after the intro, and the animation keeps running behind the menu. **B** on the main page closes the menu onto the home screen, and **A** / **START** opens it again. The ROM works in GBC mode (double speed, per-line palettes) and on a DMG (per-line BGP). To change it, edit `fw/home/gen.py` (graphics, tables, song) and `fw/home/home.asm` (engine). [RGBDS](https://rgbds.gbdev.io) builds it, and `fw/build.sh` calls `fw/home/build.sh` when `rgbasm` is found. `home.gb` is kept in git.

## Screenshots without a capture card

**Select** in the menu prints the LCD and HDMI text buffers on the USB-UART. `tools/lcd_shot.py` renders them to PNG with the real font and palette:

```sh
python tools/lcd_shot.py lcd.png --osd hdmi.png --keys "M . D D"
```

**Navigation:** up / down moves the bar, left / right changes a value, A selects, B goes back. L / R on a DualShock jump a page in long lists.

## Pages

| Page | Item | Values | What it does |
|---|---|---|---|
| Main | Resume | | back to the game |
| | Library | | SD card or internal flash |
| | Save Game | | write the cartridge save now (shown only for battery-backed carts) |
| | Reset Game | | restart the game; the save is written first |
| | Sleep | | pause, switch off HDMI and the LCD; any button wakes it up |
| Library | SD Card | | browse the card: folders, `.gb` `.gbc` `.sgb`, sizes. A on a file offers **Play** and **Write to Cartridge** |
| | Internal Flash | | games written with `tools/make_games.py` |
| | Cartridge | | the external W25Qxx flash: Play, chip info, Erase |
| Display | Display Mode | Original / Pixel Grid / Scanlines | HDMI pixel style |
| | DMG Palette | Gray / Green / Pocket / Light / Amber | colours for DMG games |
| | GBC Colors | Corrected / Raw | GBC LCD colour correction |
| | HDMI Output | On / Off | Off powers down the HDMI PLL |
| | SPI LCD | On / Off | Off holds the LCD in reset with the backlight off |
| | LCD Scaling | Fit / Crop | see [hardware.md](hardware.md#st7735s-lcd) |
| | LCD Backlight | 25 / 50 / 75 / 100 % | PWM on the BL pin |
| | Debug Overlay | Off / On | status lines, see below |
| Audio | Volume | Mute … 100 % | HDMI audio and the speaker |
| | Speaker | Off / On | sigma-delta audio on pins 76 / 75 |
| | Speaker Boost | x1 / x2 / x4 / x8 | extra gain for the speaker after DC removal (default x4) |
| Controls | Swap A / B | Off / On | |
| System | Model | Auto / Game Boy Color / Game Boy | applies when the game is reset |
| | Autosave | On / Off | |
| | Save Notifications | On / Off | "Saved" toast over the game |
| | Start-up | Last Game / Menu | what happens at power-up |
| | Sleep Timer | Off / 5 / 15 / 30 min | sleep after that long without a button press |
| | Power Mode | Normal / Battery | see below; hold **S2** for 1 s to toggle |
| | Activity LEDs | Off / On | LED0 while loading, LED1 in the menu |
| | Reset Settings | | defaults (the last game is kept) |
| Info | | | game, cartridge, ROM and save size, mode, source, SD card size, flash ID, uptime, firmware |

Library → **Sort Games** selects title, storage order, or most recently played. The browser remembers the last game for the active source. SD and internal-flash game cards show model, mapper, size, and battery. **Random Game** picks a ROM from the open list. Pin up to seven games from **Recent**, then open them from **Library → Favorites**. Hold **S2** at power-up to load the first available favorite.

**Select + Down** opens the library while playing. **Select + Up** toggles mute and restores the previous volume. Resetting from the menu asks for confirmation. **Controls → Menu Shortcut** switches between Select + Start and Select + B. S1 opens the menu in either case.

The matching bitstream adds **Game Speed** (normal, 2× and 0.5×), **Fast Boot ROM**, **Channel Mix** (stereo, narrow and mono), and an HDMI left/right test. The debug overlay shows the four active APU channels on builds with `DEBUG_OVERLAY`. On Display, **HDMI Scale** selects 3× or 2× at 480p and 5× or 4× at 720p. **TV Safe Area** moves menu text inward. **Grid Strength** and **Scanline Strength** adjust their respective effects. The LCD offers three crop positions and can turn off its backlight during HDMI play, restoring it when the menu opens. **Test Pattern** displays color bars, grayscale, and a grid. **Pocket Gray** adds a neutral DMG palette.

To use custom DMG colors, build the bitstream with `DEFS="-D CUSTOM_DMG_PALETTE"`, create the palette below, and copy it to the root of the SD card. In Display, choose **Reload SD Palette**, then **DMG Palette → Custom (SD)**. Colors are listed from lightest to darkest. A missing file uses the Pocket palette.

```sh
python3 tools/make_palette.py Palette.opal F0F2DB A9B68A 52604B 1C2421
```

**System → Skip Home Intro** opens the menu immediately. **Attract Mode** starts a separate `/Demo.gb` from SD after 30 seconds in the home menu. Press a button to return. The demo uses temporary cartridge RAM.

All settings are stored in the SPI flash at 0x7FF000 when the menu closes.

## Menu language

On matching firmware and bitstream, select **System → Language → Russian**. The Russian display covers common menu labels and choices on HDMI and LCD. Help text and some diagnostics are still in English. Studio, Android and the web remote can render the updated menu font. Existing USB settings commands continue to use English labels.

## Instant save and restore

With an experimental `SAVESTATES` bitstream, **Game → Save State** captures a snapshot at VBlank and **Load State** restores it. The snapshot lives in SDRAM until another game loads or power is lost. ROM and RAM-only cartridges, MBC1, MBC2, MBC3 without RTC, and MBC5 are supported. Turn off active cheats, the link port, and the virtual printer to use this feature.

Loading a state restores the live cartridge RAM. To also update the ordinary save file immediately, choose **Save Game**. Otherwise autosave waits for the game to write to cartridge RAM again.

Enable **Game → Rewind**, then hold **Select + Left** while playing to step back through recent states. History starts when you enable the option and is kept for the current game. Games with up to 8 KiB of cartridge RAM keep 11 recent states. Games with 32 or 64 KiB keep five, and games with 128 KiB keep two. The manual snapshot has its own slot.

## Input movies

Build with `DEFS="-D INPUT_MOVIES"`. Load a 32 KiB ROM-only game, then use **Game → Record Input Movie** or **Play Input Movie**. The playback menu lists recordings from `/Movies` for the loaded ROM, with the highest slot first. Select a recording to play it. Recording and playback reset the game and sample or apply one input byte per 70,224 core ticks. Press **S1** or send **MENU** over USB to stop. A movie can contain up to 32,768 frames. Playback checks the selected file's contents, game model and fast-boot setting.

This first version supports plain ROMs and excludes active cheats, cartridge RAM and a configured link/printer. Each run starts with a warm reset. For repeatable behavior, use games that initialize the memory they use. Input movies leave the game at the final completed frame when the menu returns.

On a Mac or PC, decode a recorded file or create one from a text script:

```sh
python3 tools/input_movie.py decode Movies/12345678-00.opm > inputs.txt
python3 tools/input_movie.py encode game.gb inputs.txt --dir Movies --slot 1
```

The script uses one line per frame with `A B S T R L U D` for A, B, Select, Start, Right, Left, Up and Down. A dot means no buttons. Use the same game model and fast-boot option on the board as in the file.

## Photo gallery (1.9.2)

Tools → **Screenshots** opens `/Screenshots`, **Print Album** opens `/Prints`, and **Photos on SD** browses the card's folders for pictures. Folders sort before BMP files. Open a photo with A. A switches between Fit and actual size, arrows pan an actual-size image, and B / Start returns to the album. Long printer pages initially open at actual size so their text stays readable. Empty folders, missing SD cards and unsupported/corrupt files show a message.

Both HDMI and the SPI LCD show pictures, including in Minimal (which can view saved printer pages but cannot emulate a printer). The running game's ROM is untouched; the game pauses and its frame is restored when the photo closes. Tools → Last Print also shows the most recent in-memory print on both displays, without requiring the saved BMP.

The decoder accepts uncompressed 24-bit BGR and 32-bit BGRX Windows BMP, bottom-up or top-down, up to 4096 × 4096. Screenshots and printer pages produced by the board work directly. Convert other photos to this format first; PNG, JPEG, indexed BMP and compressed BMP are not supported. Install both firmware and bitstream 1.9.2+; old bitstreams report that an update is required. Physical-device validation is still required.

## Virtual Printer

**Virtual Printer:** in the **Full** bitstream, enable **Tools → Virtual Printer** before printing from a compatible game. The game must use its Game Boy Printer option; Link Port can remain Off. Finished pages are available in **Tools → Last Print** on HDMI and as `/Prints/print_NNN.bmp` on microSD. **Minimal does not contain the printer hardware**; firmware 1.9.1 shows this requirement instead of an ineffective switch. The printer detection fix requires firmware 1.9.1 and a Full bitstream built from the matching sources; updating only the firmware does not fix the hardware wake-up race.

The printer regression test is `bash sim/tang/test_printer.sh` (OSS CAD Suite with Slang and Icarus). It checks a pending byte arriving before a WAIT write, the `0x81` device-ID response to INIT, receiver flush and bit alignment across a paused virtual Game Boy clock.

## Saves

| Game from | Save goes to | When |
|---|---|---|
| SD card | `<rom name>.sav` next to the ROM (same format as other emulators) | 2 s after the game last wrote its cartridge RAM, when the menu opens, before a reset or another game is loaded, and before sleep |
| internal flash | slot *n* at 0x600000 + *n* × 0x22000 (header sector + up to 128 KB) | same; only 4 KB sectors that changed are erased and written |

The hardware sets a flag on every cartridge RAM write; the firmware polls it while the game runs. Saves are read back into SDRAM when the game is loaded. MBC3 real-time clocks and MBC7 EEPROMs are not saved.

## Power page

Every power setting can be changed on its own in **Power**; *Preset* sets them all at once (Normal or Battery) and shows *Custom* after a change. Hold **S2** for 1 s to switch between the presets.

| Item | Values |
|---|---|
| HDMI Output | On / Off (PLL down, outputs tri-stated, no framebuffer traffic) |
| SDRAM Power-Down | Off / On (CKE low between accesses) |
| LCD Frame Rate | 60 / 30 fps |
| LCD Backlight | 25 … 100 % |
| LCD Auto-Dim | Off / 15 / 30 / 60 s |
| Activity LEDs | Off / On |
| Sleep Timer | Off / 5 / 15 / 30 min (sleep puts the SDRAM in self refresh) |
| Menu CPU Polling | 200 / 500 ms |

## Battery mode

System → Power Mode = **Battery**, or hold **S2** for 1 s (a short S2 still resets the game). Everything that is not needed to play on the SPI LCD is switched off:

| | Normal | Battery |
|---|---|---|
| HDMI | on | off: PLL powered down, TMDS outputs tri-stated (no current into the TV's termination), no framebuffer writes to SDRAM |
| LCD backlight | setting | at most 25 %, almost dark after 30 s without a button press, any button restores it |
| LEDs, debug lines | setting | off |
| Sleep timer | setting | 5 min when the setting is Off |
| menu CPU | wakes every 200 ms | every 500 ms |

Hold **S1** to leave Battery mode with HDMI on (useful without an LCD). The board's BL616 USB chip and power LED are outside the FPGA's control; for the longest run, power the board through the 5 V pin instead of USB-C, so the BL616 has no USB host to talk to.

## Saves on the cartridge

The cartridge flash (W25Q16 … W25Q128, size from the JEDEC ID) holds a header sector at 0, the ROM at 0x10000 and the save at the end of the chip (header sector + up to 128 KB). *Write to Cartridge* copies the ROM and the `.sav` from the SD card, checks every 64 KB block and starts the game from the cartridge; its saves are written back to the chip.

## Power saving

| Measure | How |
|---|---|
| HDMI off | **hold S1 for 1 s** (works in game, shows a toast when switching on) or Display → HDMI Output. The HDMI PLL is powered down (`RESET_P`), the 135 MHz serializer clock stops, the TMDS outputs are tri-stated and the framebuffer is no longer written. |
| Battery mode | all of the measures in one switch, see above |
| LCD off / dimmer | Display → SPI LCD, LCD Backlight |
| Sleep | Main → Sleep or System → Sleep Timer: core paused, HDMI and LCD off, LEDs off |
| Idle menu CPU | the firmware waits on `REG_WAIT`; the CPU stalls in a bus cycle until an input changes or the timeout (100–200 ms during play) passes |
| Flash | deep power-down (0xB9) after every access |
| LEDs, RGB LED | off unless enabled; the WS2812 data pin is held low |

The current draw was not measured.

## Debug overlay

![debug overlay](img/debug.png)

With *Debug Overlay = On*, the HDMI picture gets two status lines in the black border (written by the firmware four times a second):

```
FPS 60  GBC 2X  PAD -D-----S  UP 00:05:23
uCity                    MBC5     128K
```

| Field | Meaning |
|---|---|
| `FPS` | frames the Game Boy LCD produced in the last second |
| `GBC` / `DMG` | mode the core runs in |
| `1X` / `2X` | CPU speed (GBC double-speed mode) |
| `PAD UDLRABsS` | live button state: Up, Down, Left, Right, A, B, select, Start (`-` = released) |
| `UP hh:mm:ss` | time since power-up |
| second line | game name, mapper, ROM size; `*` while a save is pending |

The SPI LCD shows a compact version in its top text row.
