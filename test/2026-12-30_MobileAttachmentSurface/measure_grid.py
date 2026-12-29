"""Measure visible photo column spacing in a 1290 x 2796 simulator recording."""

import argparse
from pathlib import Path
from typing import Iterator, Optional, Tuple

import av
import numpy as np


def frames(path: Path, start: float, end: float) -> Iterator[av.VideoFrame]:
    with av.open(str(path)) as movie:
        stream = movie.streams.video[0]
        if (stream.width, stream.height) != (1290, 2796):
            raise ValueError('Use the iPhone 15 Pro Max portrait fixture at 3x')
        movie.seek(int(start / stream.time_base), stream=stream)
        for frame in movie.decode(video=0):
            if frame.time > end:
                break
            if frame.time >= start:
                yield frame


def plane(frame: av.VideoFrame, index: int) -> np.ndarray:
    source = frame.planes[index]
    return np.frombuffer(source, dtype=np.uint8).reshape(-1, source.line_size)


def coverage(frame: av.VideoFrame) -> float:
    # Synthetic landscapes are saturated. Ignore white UI and the keyboard.
    if frame.format.name not in ('yuv420p', 'yuvj420p'):
        raise ValueError('Expected 4:2:0 video. Use simctl recordVideo --codec=h264')
    chroma = [np.abs(plane(frame, i)[600:1260:8, 45:600:6].astype(int) - 128)
              for i in (1, 2)]
    return float(np.mean(np.maximum(*chroma) > 22))


def separators(frame: av.VideoFrame) -> Optional[Tuple[float, float]]:
    # Locate the two narrow bright gaps inside the grid. The outer shell
    # grows on purpose and its width cannot be used to estimate cell size.
    y = plane(frame, 0)[1780:2350:5, :1290].mean(axis=0)
    contrast = y[130:1180] - (y[120:1170] + y[140:1190]) / 2
    peaks = np.flatnonzero(contrast > 25) + 130
    runs = np.split(peaks, np.flatnonzero(np.diff(peaks) > 1) + 1)
    centers = [float((r[0] + r[-1]) / 2) for r in runs if 3 <= len(r) <= 11]
    left = [v for v in centers if 180 < v < 590]
    right = [v for v in centers if 650 < v < 1070]
    if len(left) == len(right) == 1:
        return left[0], right[0]
    return None


def measure(path: Path, start: float, end: float, check: bool) -> None:
    readings = []
    for frame in frames(path, start, end):
        if coverage(frame) < 0.10:
            continue
        pair = separators(frame)
        if pair is not None:
            readings.append((frame.time, *pair, pair[1] - pair[0]))
    if not readings:
        raise ValueError(f'No visible pair of gaps in {start}..{end}')
    t, left, right, spacing = np.array(readings).T
    print(f'{t[0]:.3f}..{t[-1]:.3f}s, {len(t)} measurements, '
          f'left {left.min():.1f}..{left.max():.1f}, right {right.min():.1f}..{right.max():.1f}, '
          f'spacing {spacing.min():.1f}..{spacing.max():.1f} px')
    if check:
        # 408 pt of content, two 2 pt gaps, three 404 px columns at 3x.
        if len(t) < 5 or t[-1] - t[0] < 0.14:
            raise ValueError('Too few distinct transition frames to verify spacing')
        if np.max(np.abs(spacing - 410)) > 2:
            raise ValueError('Unexpected column spacing during expansion')


def measure_fade(path: Path, start: float, end: float, check: bool) -> None:
    # The coordinate tests pick the middle cell in row two. The upper right
    # unselected tile is clear of both the flying item and the keyboard.
    readings = []
    for frame in frames(path, start, end):
        uv = [plane(frame, i)[660:720, 475:594].mean() for i in (1, 2)]
        readings.append((frame.time, *uv))
    if len(readings) < 3:
        raise ValueError('Include the opaque grid and the revealed chat in the interval')
    data = np.array(readings)
    samples = data[:, 1:] - data[-1, 1:]
    reference = samples[0]
    if np.linalg.norm(reference) < 20:
        raise ValueError('The selected interval does not cover a gallery exit')
    strength = samples @ reference / (reference @ reference)
    steps = []
    for t, value in zip(data[:, 0], strength):
        if 0.05 < value < 0.95 and (not steps or abs(value - steps[-1][1]) > 0.04):
            steps.append((t, value))
    print(f'{start:.3f}..{end:.3f}s, {len(steps)} intermediate levels',
          ' '.join(f'{t:.3f}s={value:.0%}' for t, value in steps))
    if check and (len(steps) < 3 or np.max(np.diff(strength)) > 0.08):
        raise ValueError('Grid vanished abruptly or reappeared during the fade')


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('recording', type=Path)
    parser.add_argument('intervals', nargs='+', help='START:END in seconds, one per transition')
    parser.add_argument('--fade', action='store_true', help='Measure gallery exit instead of spacing')
    parser.add_argument('--check', action='store_true', help='Require stable spacing or gradual fade')
    args = parser.parse_args()
    for interval in args.intervals:
        start, end = map(float, interval.split(':'))
        operation = measure_fade if args.fade else measure
        operation(args.recording, start, end, args.check)


if __name__ == '__main__':
    main()
