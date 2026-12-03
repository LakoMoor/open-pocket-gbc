"""Compare four-channel diagnostic ROM recordings from a Game Boy and Tang Nano."""

import argparse
from array import array
import math
from pathlib import Path
import sys
import wave

CHANNELS = ('Pulse 1', 'Pulse 2', 'Wave', 'Noise')
CYCLE_SECONDS = 78 / (4194304 / 70224)


def analyze(path, first_tone):
    if not math.isfinite(first_tone) or first_tone < 0:
        raise ValueError('the first-tone offset must be a nonnegative finite number')
    with wave.open(str(path), 'rb') as audio:
        rate, channels = audio.getframerate(), audio.getnchannels()
        if audio.getsampwidth() != 2 or channels not in (1, 2) or rate < 2:
            raise ValueError(f'{path} must be a 16-bit mono or stereo PCM WAV file')
        result = []
        for index in range(len(CHANNELS)):
            start = round(rate * (first_tone + index * CYCLE_SECONDS + 0.1))
            length = round(rate * 0.7)
            if start < 0 or start + length > audio.getnframes():
                raise ValueError(f'{path} does not contain all four tone windows')
            audio.setpos(start)
            data = audio.readframes(length)
            if len(data) != length * channels * 2:
                raise ValueError(f'{path} ended early')
            values = array('h', data)
            if sys.byteorder == 'big':
                values.byteswap()
            result.append(tuple(measure(values[channel::channels], rate) for channel in range(channels)))
        return result


def measure(samples, rate):
    center = sum(samples) / len(samples)
    rms = math.sqrt(sum((sample - center) ** 2 for sample in samples) / len(samples))
    peak = max(abs(sample - center) for sample in samples)
    # Hysteresis rejects low-level crossings from quantization and background noise.
    gate = max(8, rms * 0.2)
    below = False
    crossings = []
    for index, sample in enumerate(samples):
        if sample < center - gate:
            below = True
        elif below and sample > center + gate:
            crossings.append(index)
            below = False
    hz = (len(crossings) - 1) * rate / (crossings[-1] - crossings[0]) if len(crossings) > 1 else None
    return dbfs(rms), dbfs(peak), hz


def dbfs(value):
    return 20 * math.log10(value / 32768) if value else -math.inf


def summarize(label, reports):
    print(label)
    print(f'{"Tone":<8} {"Side":<4} {"RMS dBFS":>9} {"Peak dBFS":>10} {"Fund. Hz":>9}')
    for name, channels in zip(CHANNELS, reports):
        for side, (rms, peak, hz) in zip('LR' if len(channels) == 2 else 'M', channels):
            # The noise waveform is aperiodic, so its zero crossings are not a pitch.
            pitch = f'{hz:.1f}' if hz is not None and name != 'Noise' else '-'
            print(f'{name:<8} {side:<4} {rms:9.1f} {peak:10.1f} {pitch:>9}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('game_boy', type=Path)
    parser.add_argument('tang_nano', type=Path)
    parser.add_argument('--game-boy-start', type=float, default=0, help='seconds to the first tone')
    parser.add_argument('--tang-start', type=float, default=0, help='seconds to the first tone')
    args = parser.parse_args()
    try:
        reference = analyze(args.game_boy, args.game_boy_start)
        tang = analyze(args.tang_nano, args.tang_start)
    except (OSError, EOFError, ValueError, wave.Error) as error:
        parser.exit(1, f'{error}\n')
    summarize('Game Boy', reference)
    print()
    summarize('Tang Nano', tang)


if __name__ == '__main__':
    main()
