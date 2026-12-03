"""Write the four shade colors for a custom Open Pocket GBC DMG palette."""

import argparse
from pathlib import Path
import re


def rgb(text):
    text = text.removeprefix('#')
    if not re.fullmatch(r'[0-9a-fA-F]{6}', text):
        raise argparse.ArgumentTypeError('expected a color in RRGGBB form')
    return bytes.fromhex(text)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path, help='Palette.opal at the root of the SD card')
    parser.add_argument('shades', nargs=4, type=rgb, help='four colors from lightest to darkest')
    args = parser.parse_args()
    args.output.write_bytes(b'OPPL' + b''.join(args.shades))


if __name__ == '__main__':
    main()
