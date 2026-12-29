"""Track the moving handle independently of the Flutter layout trace (iOS 26.2)."""
from __future__ import annotations

import sys
import subprocess
from pathlib import Path

import cv2
import numpy as np

from measure import pixels


def track(path: Path) -> None:
    # Project every frame to the same 201 x 437 geometry as MobileMenuHandoff.
    # A flat surface surrounds a centred, darker handle. The horizontal slice
    # works on both settings and model sheets, including over the sidebar.
    template = np.full((7, 37), 250, dtype=np.uint8)
    template[2:5, 10:27] = np.array([212, 194, 203], np.uint8)[:, None]
    positions = []
    menu = []
    filters = 'scale=201:437,format=gray,setpts=N/(30*TB)'
    with subprocess.Popen(pixels(path, filters), stdout=subprocess.PIPE) as proc:
        assert proc.stdout
        while block := proc.stdout.read(437 * 201):
            frame = np.frombuffer(block, np.uint8).reshape(437, 201)
            band = frame[:, 82:119]
            result = cv2.matchTemplate(band, template, cv2.TM_CCOEFF_NORMED)
            y = int(result.argmax())
            positions.append(437 - y + 2 if result[y, 0] >= .80 else 0)
            menu.append(int(np.sum(frame[55:150, 90:188] < 170)))
        if proc.wait():
            raise RuntimeError('Failed to decode video')
    print(path.parent.name, len(positions), 'frames')
    # The motion is short. Look backwards from clusters of stationary frames.
    positions = np.array(positions)
    menu = np.array(menu)
    targets = [270, 265]
    if 'settings' in path.parent.name:
        targets = [393, 265] if 'only' in path.parent.name else [393]
    for target in targets:
        stationary = np.flatnonzero(abs(positions-target) <= 1)
        events = np.split(stationary, np.where(np.diff(stationary) > 6)[0]+1)
        for event in events:
            # Static screens may have very few recorded frames in VFR video.
            # Require a rising sequence below as well as a stationary cluster.
            if len(event) < 4:
                continue
            start = int(event[0])
            while start > 0 and 0 < positions[start-1] <= target+2:
                start -= 1
            route = np.r_[0, positions[start:event[0]+1]]
            if len(route) < 6:
                print('check start', event[0], positions[event[0]-17:event[0]+2])
                continue
            # Transition from menu rows to background in the top right.
            endings = np.flatnonzero((menu[:-1] >= 250) & (menu[1:] < 250)) + 1
            prior = endings[(endings < start) & (endings > start-180)]
            gap = start-prior[-1] if len(prior) else None
            print(f'frame={start}, target={target}, gap_frames={gap}, '
                  f'max={np.diff(route).max()/target:.1%}', route.tolist())


if __name__ == '__main__':
    for filename in sys.argv[1:]:
        track(Path(filename))
