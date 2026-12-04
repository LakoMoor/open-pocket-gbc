"""Read or create Open Pocket GBC frame-aligned input movies on a PC."""

import argparse
from pathlib import Path
import struct
import zlib

HEADER = struct.Struct('<4sIIII')
MAGIC = b'OPM1'
BUTTONS = 'ABSTRLUD'
MAX_FRAMES = 32768
MODES = {'auto': 0, 'gbc': 1, 'dmg': 2}


def unpack_movie(data):
    if len(data) < HEADER.size:
        raise ValueError('truncated movie header')
    magic, rom_crc, mode, frames, input_crc = HEADER.unpack_from(data)
    if magic != MAGIC or mode not in (0, 1, 2, 4, 5, 6):
        raise ValueError('invalid movie magic or mode')
    payload = data[HEADER.size:]
    if not 0 < frames <= MAX_FRAMES or len(payload) != frames:
        raise ValueError('invalid frame count')
    if zlib.crc32(payload) != input_crc:
        raise ValueError('input checksum mismatch')
    return rom_crc, mode, payload


def parse_frames(text):
    frames = bytearray()
    for number, line in enumerate(text.splitlines(), start=1):
        keys = ''.join(line.partition('#')[0].upper().split())
        if not keys:
            continue
        if keys == '.':
            frames.append(0)
        elif set(keys) <= set(BUTTONS) and len(keys) == len(set(keys)):
            frames.append(sum(1 << BUTTONS.index(key) for key in keys))
        else:
            raise ValueError(f'line {number}: use {BUTTONS} or a dot for no buttons')
    if not 0 < len(frames) <= MAX_FRAMES:
        raise ValueError(f'expected 1 to {MAX_FRAMES} frames')
    return bytes(frames)


def pack_movie(rom, mode, frames):
    if len(rom) != 0x8000 or rom[0x147] != 0 or rom[0x149] != 0:
        raise ValueError('expected a 32 KiB ROM-only game without cartridge RAM')
    rom_crc = zlib.crc32(rom)
    return rom_crc, HEADER.pack(MAGIC, rom_crc, mode, len(frames), zlib.crc32(frames)) + frames


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    command = parser.add_subparsers(dest='command', required=True)
    decode = command.add_parser('decode', help='write one line of buttons per frame to stdout')
    decode.add_argument('movie', type=Path)
    encode = command.add_parser('encode', help='create a named movie file from a text input script')
    encode.add_argument('rom', type=Path)
    encode.add_argument('frame_text', type=Path)
    encode.add_argument('--dir', type=Path, default=Path('.'), help='output directory, such as the SD card Movies folder')
    encode.add_argument('--slot', type=int, default=0, choices=range(100), metavar='0-99')
    encode.add_argument('--model', choices=MODES, default='auto')
    encode.add_argument('--fast-boot', action='store_true')
    args = parser.parse_args()
    try:
        if args.command == 'decode':
            rom_crc, mode, frames = unpack_movie(args.movie.read_bytes())
            model = next(name for name, value in MODES.items() if value == mode & 3)
            print(f'# ROM CRC32 {rom_crc:08x}, model {model}, fast boot {bool(mode & 4)}')
            for frame in frames:
                print(''.join(key for i, key in enumerate(BUTTONS) if frame & (1 << i)) or '.')
        else:
            mode = MODES[args.model] | (4 if args.fast_boot else 0)
            rom_crc, movie = pack_movie(args.rom.read_bytes(), mode, parse_frames(args.frame_text.read_text()))
            out = args.dir / f'{rom_crc:08x}-{args.slot:02d}.opm'
            with out.open('xb') as file:
                file.write(movie)
            print(out)
    except (OSError, ValueError) as error:
        parser.exit(1, f'{error}\n')


if __name__ == '__main__':
    main()
