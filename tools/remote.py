#!/usr/bin/env python3
"""Remote control for Open Pocket GBC over the Tang Nano 20K USB-UART (rtl/io/uart_pad.sv).

  python tools/remote.py                      interactive: keys below, q quits
  python tools/remote.py "M . D D A . 2 M"    run a sequence

The firmware log arriving on the same port is printed while a sequence runs.
Interactive keys: arrows = d-pad, z = B, x = A, Enter = Start, Backspace = Select,
                  m = menu (S1), r = reset game (S2), q = quit
Sequence tokens:
  U D L R A B S(elect) T(start) M(enu) X(reset)   tap: press for --hold seconds, then release
  +K / -K                                         press / release K and keep it
  .                                               wait --gap seconds
  <number>                                        wait that many seconds (e.g. 2 or 0.5)
"""
import argparse
import os
import sys
import time

import serial
import serial.tools.list_ports

BUTTONS = set('UDLRABSTMX')


def find_port():
    ports = serial.tools.list_ports.comports()
    candidates = [p for p in ports if p.vid == 0x0403 and p.pid == 0x6010]
    if sys.platform == 'darwin':
        # The FT2232 exposes both JTAG (A) and the board UART (B). Prefer
        # macOS callout nodes to their matching /dev/tty.* dial-in nodes.
        callout = [p for p in candidates if p.device.startswith('/dev/cu.')]
        candidates = callout or candidates
    if candidates:
        return max(candidates, key=lambda p: (p.location or '', p.device)).device
    if len(ports) == 1:
        return ports[0].device
    sys.exit('board UART not found, use --port (available: %s)' % ', '.join(p.device for p in ports))


def probe(port):
    """Read the firmware identity without pressing controller buttons."""
    with serial.Serial(port, 115200, timeout=0.25, write_timeout=1) as link:
        link.reset_input_buffer()
        deadline = time.monotonic() + 4
        while time.monotonic() < deadline:
            link.write(b'?')
            response = link.read_until(b'\n', 512)
            hello = response.find(b'#HELLO ')
            if hello != -1 and response.endswith(b'\n'):
                return response[hello:].decode('ascii', 'replace').strip()
    raise SystemExit(f'No firmware response on {port} (the identity query needs firmware 1.9 or later)')


class Pad:
    def __init__(self, port, hold, gap):
        self.s = serial.Serial(port, 115200, timeout=0)
        self.hold, self.gap = hold, gap
        self.s.write(b'0')

    def sleep(self, t):
        # waits while echoing the firmware log (the board's UART TX) to stdout
        end = time.time() + t
        while True:
            b = self.s.read(256)
            if b:
                sys.stdout.write(b.decode('latin-1').replace(chr(13), ''))
                sys.stdout.flush()
            left = end - time.time()
            if left <= 0:
                break
            time.sleep(min(left, 0.02))

    def press(self, k):
        self.s.write(k.upper().encode())

    def release(self, k):
        self.s.write(k.lower().encode())

    def tap(self, k, hold=None):
        self.press(k)
        self.sleep(self.hold if hold is None else hold)
        self.release(k)
        self.sleep(self.gap)

    def run(self, seq):
        for tok in seq.split():
            if tok == '.':
                self.sleep(self.gap)
            elif tok[0] in '+-' and len(tok) == 2 and tok[1].upper() in BUTTONS:
                (self.press if tok[0] == '+' else self.release)(tok[1])
            elif tok.upper() in BUTTONS:
                self.tap(tok)
            else:
                self.sleep(float(tok))
        self.s.write(b'0')


def console_keys():
    if os.name == 'nt':
        import msvcrt
        arrows = {b'H': b'A', b'P': b'B', b'K': b'D', b'M': b'C'}
        while True:
            key = msvcrt.getch()
            yield b'\x1b[' + arrows.get(msvcrt.getch(), b'?') if key in (b'\xe0', b'\x00') else key
    else:
        import select
        import termios
        import tty
        fd = sys.stdin.fileno()
        if not sys.stdin.isatty():
            raise SystemExit('interactive mode needs a terminal; pass a button sequence instead')
        saved = termios.tcgetattr(fd)
        try:
            tty.setcbreak(fd)
            while key := os.read(fd, 1):
                if key == b'\x1b':
                    for _ in range(2):
                        if not select.select([fd], [], [], 0.06)[0]:
                            break
                        key += os.read(fd, 1)
                yield key
        finally:
            termios.tcsetattr(fd, termios.TCSADRAIN, saved)


def interactive(pad):
    keymap = {
        b'z': 'B', b'x': 'A', b'\r': 'T', b'\n': 'T', b'\x08': 'S', b'\x7f': 'S', b'm': 'M', b'r': 'X',
        b'\x1b[A': 'U', b'\x1b[B': 'D', b'\x1b[C': 'R', b'\x1b[D': 'L',
    }
    print('arrows = d-pad, z = B, x = A, Enter = Start, Backspace = Select, m = menu, r = reset, q = quit')
    keys = console_keys()
    try:
        for key in keys:
            if key.lower() == b'q':
                break
            key = keymap.get(key if len(key) > 1 else key.lower())
            if key:
                pad.tap(key, 0.12)
    finally:
        keys.close()


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('seq', nargs='?', help='button sequence (default: interactive)')
    ap.add_argument('--port', help='serial port (default: auto)')
    ap.add_argument('--probe', action='store_true', help='read the connected firmware identity without pressing buttons')
    ap.add_argument('--hold', type=float, default=0.12, help='tap length in seconds')
    ap.add_argument('--gap', type=float, default=0.35, help='pause after a tap / for "."')
    a = ap.parse_args()
    port = a.port or find_port()
    if a.probe:
        if a.seq:
            ap.error('--probe does not take a button sequence')
        print(probe(port))
        return
    pad = Pad(port, a.hold, a.gap)
    try:
        if a.seq:
            pad.run(a.seq)
        else:
            interactive(pad)
    finally:
        try:
            pad.s.write(b'0')
        finally:
            pad.s.close()


if __name__ == '__main__':
    main()
