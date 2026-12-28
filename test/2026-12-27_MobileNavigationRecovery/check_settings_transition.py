"""Check the light 402x874 synthetic iPhone settings transition, in decode order."""
from __future__ import annotations

import argparse
import subprocess
from pathlib import Path

WIDTH = 201
HEIGHT = 437


def sample(frame: bytes, start: int, stop: int) -> bytes:
    return b''.join(
        frame[y * WIDTH + start:y * WIDTH + stop:2]
        for y in range(69, 350, 2)
    )


def check(path: Path) -> bool:
    # Simulator timestamps can be irregular. Assign fresh timestamps after
    # decoding so no short-lived frames get dropped or duplicated.
    command = [
        'ffmpeg', '-loglevel', 'fatal', '-i', str(path),
        '-vf', 'scale=201:437,format=gray,setpts=N/(30*TB)',
        '-fps_mode', 'passthrough', '-f', 'rawvideo', '-',
    ]
    blank = []
    count = 0
    chat = settings = False
    with subprocess.Popen(command, stdout=subprocess.PIPE) as decoder:
        assert decoder.stdout is not None
        while frame := decoder.stdout.read(WIDTH * HEIGHT):
            if len(frame) != WIDTH * HEIGHT:
                raise RuntimeError('Incomplete decoded frame')
            left = sample(frame, 3, 132)
            right = sample(frame, 140, 190)
            dark_left = sum(value < 195 for value in left)
            dark_right = sum(value < 195 for value in right)
            if dark_left > 800 and 40 < dark_right < 200:
                chat = True
            if chat and 300 < dark_left < 650 and 100 < dark_right < 290:
                settings = True
            if min(left) > 215 and dark_right >= 12:
                blank.append(count)
            count += 1
        if decoder.wait() != 0 or not settings:
            raise RuntimeError('Expected a complete light-mode chat to settings recording')
    print(f'{path.name}  frames={count}  blank={len(blank)}  indices={blank[:10]}')
    return not blank


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('recordings', nargs='+', type=Path)
    args = parser.parse_args()
    results = [check(path) for path in args.recordings]
    if not all(results):
        raise SystemExit(1)


if __name__ == '__main__':
    main()
