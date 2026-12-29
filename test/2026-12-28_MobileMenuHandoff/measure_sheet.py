"""Measure vertical steps in light-mode simulator recordings of the toolbar test."""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import numpy as np


WIDTH, HEIGHT = 201, 437


def measure(path: Path) -> None:
    # Do not resample by FPS. simctl records variable-rate frames and may
    # emit non-monotonic PTS. Compare decoded geometry, not inferred FPS.
    command = [
        'ffmpeg', '-loglevel', 'fatal', '-i', str(path),
        '-vf', f'scale={WIDTH}:{HEIGHT},format=gray,setpts=N/(30*TB)',
        '-fps_mode', 'passthrough', '-f', 'rawvideo', '-',
    ]
    with subprocess.Popen(command, stdout=subprocess.PIPE) as process:
        assert process.stdout is not None
        visible: list[int] = []
        resting: list[int] = []
        while block := process.stdout.read(WIDTH * HEIGHT):
            if len(block) != WIDTH * HEIGHT:
                raise ValueError('Partial frame')
            frame = np.frombuffer(block, np.uint8).reshape(HEIGHT, WIDTH)
            # The left strip avoids the toolbar popup and the centred handle.
            # Find the first four near-white rows of the floating panel.
            band = np.median(frame[130:, 32:64], axis=1)
            blocks = np.flatnonzero(np.convolve(band > 252, [1] * 4, 'valid') == 4)
            extent = HEIGHT - 130 - int(blocks[0]) if blocks.size else 0
            if 145 <= extent <= 280 and np.median(frame[100:142, 22:50]) < 214:
                resting.append(len(visible))
            visible.append(extent)
        if process.wait() != 0:
            raise ValueError('Decode failed')
    events: list[list[int]] = []
    for index in resting:
        if not events or index - events[-1][-1] > 8:
            events.append([])
        events[-1].append(index)
    events = [event for event in events if len(event) >= 8]
    if len(events) != 4:
        raise ValueError(f'Expected four toolbar sheets, found {len(events)}')
    print(path.name, len(visible), 'decoded frames')
    for i, group in enumerate(events):
        target = int(np.median([visible[k] for k in group]))
        start = group[0]
        while start and 0 < visible[start - 1] < target + 5:
            start -= 1
        steps = [0]
        for y in visible[start:group[-1] + 1]:
            if y > steps[-1] + 1:
                steps.append(y)
            if y >= target - 2:
                break
        if abs(steps[-1] - target) > 4:
            raise ValueError('Panel boundary lost')
        largest = max(b - a for a, b in zip(steps, steps[1:]))
        print(i + 1, 'context' if i % 2 == 0 else 'model',
              f'height={target} maxStep={largest} pct={largest * 100 / target:.1f}',
              'positions=', steps)


if __name__ == '__main__':
    for video in sys.argv[1:]:
        measure(Path(video))
