"""Apply an IPS or BPS patch to a ROM on the PC."""

import argparse
from pathlib import Path
import zlib

ROM_LIMIT = 0x600000


def apply_ips(source, patch):
    target = bytearray(source)
    pos = 5
    while True:
        marker = patch[pos:pos + 3]
        pos += 3
        if marker == b'EOF':
            tail = patch[pos:]
            if not tail:
                return bytes(target)
            if len(tail) != 3:
                raise ValueError('invalid IPS size after EOF')
            size = int.from_bytes(tail, 'big')
            if size > ROM_LIMIT:
                raise ValueError('IPS output exceeds the ROM size limit')
            return bytes(target[:size]).ljust(size, b'\x00')
        if len(marker) != 3 or pos + 2 > len(patch):
            raise ValueError('truncated IPS record')
        offset = int.from_bytes(marker, 'big')
        length = int.from_bytes(patch[pos:pos + 2], 'big')
        pos += 2
        if length:
            data = patch[pos:pos + length]
            if len(data) != length:
                raise ValueError('truncated IPS data')
            pos += length
        else:
            if pos + 3 > len(patch):
                raise ValueError('truncated IPS repeat')
            length = int.from_bytes(patch[pos:pos + 2], 'big')
            data = patch[pos + 2:pos + 3] * length
            pos += 3
        end = offset + length
        if end > ROM_LIMIT:
            raise ValueError('IPS output exceeds the ROM size limit')
        if end > len(target):
            target.extend(b'\x00' * (end - len(target)))
        target[offset:end] = data


def apply_bps(source, patch):
    if len(patch) < 16:
        raise ValueError('truncated BPS patch')
    end = len(patch) - 12
    source_crc, target_crc, patch_crc = (
        int.from_bytes(patch[i:i + 4], 'little') for i in range(end, len(patch), 4)
    )
    if zlib.crc32(patch[:-4]) != patch_crc:
        raise ValueError('BPS patch checksum mismatch')
    if zlib.crc32(source) != source_crc:
        raise ValueError('BPS source checksum mismatch')
    pos = 4

    def number():
        nonlocal pos
        delta = 0
        for shift in range(0, 35, 7):
            if pos >= end:
                raise ValueError('truncated BPS number')
            byte = patch[pos]
            pos += 1
            delta += (byte & 127) << shift
            if byte & 128:
                return delta
            delta += 128 << shift
        raise ValueError('BPS number exceeds supported range')

    source_size, target_size, metadata_size = number(), number(), number()
    if source_size != len(source) or target_size > ROM_LIMIT or pos + metadata_size > end:
        raise ValueError('invalid BPS header sizes')
    pos += metadata_size
    target = bytearray()
    source_from = target_from = 0
    while pos < end:
        command = number()
        length, mode = (command >> 2) + 1, command & 3
        if len(target) + length > target_size:
            raise ValueError('BPS command exceeds the output size')
        if mode == 0:
            start = len(target)
            if start + length > len(source):
                raise ValueError('BPS source read exceeds the input size')
            target.extend(source[start:start + length])
        elif mode == 1:
            if pos + length > end:
                raise ValueError('truncated BPS target data')
            target.extend(patch[pos:pos + length])
            pos += length
        else:
            relative = number()
            delta = -(relative >> 1) if relative & 1 else relative >> 1
            if mode == 2:
                source_from += delta
                if source_from < 0 or source_from + length > len(source):
                    raise ValueError('BPS source copy exceeds the input size')
                target.extend(source[source_from:source_from + length])
                source_from += length
            else:
                target_from += delta
                if target_from < 0 or target_from >= len(target):
                    raise ValueError('BPS target copy starts outside the written output')
                for _ in range(length):
                    target.append(target[target_from])
                    target_from += 1
    if len(target) != target_size or zlib.crc32(target) != target_crc:
        raise ValueError('BPS output size or checksum mismatch')
    return bytes(target)


def apply_patch(source, patch):
    if len(source) > ROM_LIMIT:
        raise ValueError('source exceeds the ROM size limit')
    if patch.startswith(b'PATCH'):
        return apply_ips(source, patch)
    if patch.startswith(b'BPS1'):
        return apply_bps(source, patch)
    raise ValueError('expected an IPS or BPS patch')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    parser.add_argument('patch', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    try:
        result = apply_patch(args.source.read_bytes(), args.patch.read_bytes())
        with args.output.open('xb') as output:
            output.write(result)
    except (OSError, ValueError) as error:
        parser.exit(1, f'{error}\n')


if __name__ == '__main__':
    main()
