import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from input_movie import pack_movie, parse_frames, unpack_movie


class InputMovieTests(unittest.TestCase):
    def test_round_trip(self):
        frames = parse_frames("# start\n.\na L\nB R u\n")
        self.assertEqual(frames, bytes([0, 0x21, 0x52]))
        checksum, data = pack_movie(bytes(32768), 5, frames)
        self.assertEqual(unpack_movie(data), (checksum, 5, frames))

    def test_invalid_input_and_damaged_movie(self):
        for text in ('\n', 'AA', 'X', 'A .'):
            with self.assertRaises(ValueError):
                parse_frames(text)
        _, data = pack_movie(bytes(32768), 0, bytes([1, 2]))
        with self.assertRaisesRegex(ValueError, 'checksum'):
            unpack_movie(data[:-1] + b'\x03')
        with self.assertRaisesRegex(ValueError, 'frame count'):
            unpack_movie(data[:-1])

    def test_rejects_cartridge_ram(self):
        rom = bytearray(32768)
        rom[0x149] = 2
        with self.assertRaisesRegex(ValueError, 'ROM-only'):
            pack_movie(rom, 0, bytes([0]))


if __name__ == '__main__':
    unittest.main()
