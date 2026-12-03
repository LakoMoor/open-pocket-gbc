import sys
import unittest
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rom_patch import apply_patch


def number(value):
    encoded = bytearray()
    while value >= 128:
        encoded.append(value & 127)
        value = (value >> 7) - 1
    encoded.append(value | 128)
    return bytes(encoded)


def bps(source, target, actions):
    prefix = b'BPS1' + number(len(source)) + number(len(target)) + number(0) + actions
    for data in (source, target):
        prefix += zlib.crc32(data).to_bytes(4, 'little')
    return prefix + zlib.crc32(prefix).to_bytes(4, 'little')


class RomPatchTest(unittest.TestCase):
    def test_ips_records_and_extension(self):
        patch = b'PATCH\x00\x00\x01\x00\x02xy\x00\x00\x05\x00\x00\x00\x03zEOF'
        self.assertEqual(apply_patch(b'abcd', patch), b'axyd\x00zzz')
        self.assertEqual(apply_patch(b'abcd', patch + b'\x00\x00\x04'), b'axyd')

    def test_ips_rejects_truncated_record(self):
        with self.assertRaises(ValueError):
            apply_patch(b'abcd', b'PATCH\x00\x00\x01\x00\x02x')

    def test_bps_all_commands_with_overlapping_copy(self):
        source, target = b'abcd', b'abXcdcdcd'
        actions = number(4) + number(1) + b'X' + number(6) + number(4) + number(15) + number(6)
        patch = bps(source, target, actions)
        self.assertEqual(apply_patch(source, patch), target)
        with self.assertRaisesRegex(ValueError, 'source checksum'):
            apply_patch(b'abcX', patch)

    def test_bps_multibyte_numbers_and_invalid_target_copy(self):
        source = b'x' * 1024
        self.assertEqual(apply_patch(source, bps(source, source, number(4092))), source)
        with self.assertRaisesRegex(ValueError, 'outside'):
            apply_patch(b'', bps(b'', b'x', number(3) + number(0)))


if __name__ == '__main__':
    unittest.main()
