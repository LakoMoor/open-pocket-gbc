#!/usr/bin/env python3
"""Record the HDMI capture card while sending a button sequence, then make a GIF / MP4.

  python tools/record.py docs/img/menu.gif "1 M . D D . R R . M" --secs 8
  python tools/record.py docs/img/play.mp4 "2 +R 1.5 -R A" --secs 6

Needs ffmpeg (FFMPEG env var or on PATH) and a capture card named "USB2.0 HD" / "USB3.0 UHD".
The GIF is cropped to the 480p picture area and scaled to --width.
"""
import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time

WIN_FFMPEG = r'E:\tools\ffmpeg\ffmpeg-N-127617-g94cba3150c-win64-gpl\bin\ffmpeg.exe'
FFMPEG = os.environ.get('FFMPEG') or shutil.which('ffmpeg') or WIN_FFMPEG


def capture_args(device):
    if sys.platform == 'darwin':
        if device is None:
            result = subprocess.run([FFMPEG, '-hide_banner', '-f', 'avfoundation', '-list_devices', 'true', '-i', ''],
                                    capture_output=True, text=True)
            video = result.stderr.split('AVFoundation audio devices')[0]
            match = re.search(r'\[(\d+)\].*\b(?:USB[23][.]0 U?HD|USB Video|HDMI Capture)\b', video, re.IGNORECASE)
            if not match:
                sys.exit(video + '\nCapture card not found. Use --device INDEX with the video device list above.')
            device = match[1]
        return ['-f', 'avfoundation', '-framerate', '30', '-video_size', '1280x720', '-i', device + ':none']
    if sys.platform.startswith('linux'):
        return ['-f', 'v4l2', '-video_size', '1280x720', '-i', device or '/dev/video0']
    if device is None:
        result = subprocess.run([FFMPEG, '-hide_banner', '-list_devices', 'true', '-f', 'dshow', '-i', 'dummy'],
                                capture_output=True, text=True)
        match = re.search(r'"(USB[23][.]0 U?HD)"', result.stderr)
        if not match:
            sys.exit('Capture card not found. Use --device NAME.')
        device = match[1]
    return ['-f', 'dshow', '-video_size', '1280x720', '-i', 'video=' + device]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('out')
    ap.add_argument('seq', nargs='?', default='')
    ap.add_argument('--secs', type=float, default=6)
    ap.add_argument('--start', type=float, default=1.0, help='seconds of video before the sequence starts')
    ap.add_argument('--width', type=int, default=480)
    ap.add_argument('--fps', type=int, default=20)
    ap.add_argument('--full', action='store_true', help='keep the whole 16:9 frame (default: crop to 4:3)')
    ap.add_argument('--port')
    ap.add_argument('--device', help='capture input index (macOS), path (Linux) or name (Windows)')
    ap.add_argument('--frame', type=float, metavar='DELAY', help='save one frame after DELAY seconds')
    a = ap.parse_args()

    capture = [FFMPEG, '-hide_banner', '-loglevel', 'error', '-y'] + capture_args(a.device)
    if a.frame is not None:
        subprocess.run(capture + ['-ss', str(a.frame), '-frames:v', '1', a.out], check=True)
        return
    with tempfile.TemporaryDirectory(prefix='open-pocket-record-') as tmp:
        raw = os.path.join(tmp, 'capture.mkv')
        rec = subprocess.Popen(capture + ['-t', str(a.secs + 1.5), '-c:v', 'libx264', '-preset', 'ultrafast',
                                          '-crf', '12', raw])
        try:
            if a.seq:
                from remote import Pad, find_port
                pad = Pad(a.port or find_port(), 0.12, 0.35)
                time.sleep(1.5 + a.start)
                threading.Thread(target=pad.run, args=(a.seq,)).start()
            if rec.wait():
                sys.exit('capture failed')
        finally:
            if rec.poll() is None:
                rec.terminate()
                rec.wait()

        vf = '%sfps=%d,scale=%d:-1:flags=lanczos' % ('' if a.full else 'crop=960:720:160:0,', a.fps, a.width)
        output = [FFMPEG, '-hide_banner', '-loglevel', 'error', '-y', '-ss', '1.0', '-i', raw]
        if a.out.endswith('.gif'):
            vf += ',split[s0][s1];[s0]palettegen=max_colors=256[p];[s1][p]paletteuse'
            subprocess.run(output + ['-vf', vf, '-loop', '0', a.out], check=True)
        else:
            subprocess.run(output + ['-vf', vf, '-pix_fmt', 'yuv420p', '-movflags', '+faststart', a.out], check=True)
    print('%s: %d KB' % (a.out, os.path.getsize(a.out) // 1024))


if __name__ == '__main__':
    main()
