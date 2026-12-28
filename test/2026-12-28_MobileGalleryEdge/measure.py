"""Measure subpixel seams on the simulator-only synthetic album, in memory."""
import io
from pathlib import Path
import subprocess
import sys
import time

import numpy as np
from PIL import Image


DEVICE = sys.argv[1]
APP = 'com.cyjai.astrion.astrionMobile'


def sim(*args: str) -> bytes:
    return subprocess.check_output(
        ['xcrun', 'simctl', *args],
        stderr=subprocess.DEVNULL,
    )


def measure(dark: bool) -> None:
    root = Path(sim('get_app_container', DEVICE, APP, 'data').decode().strip())
    state = root / 'tmp/gallery-edge-state.txt'
    sim('ui', DEVICE, 'appearance', 'dark' if dark else 'light')
    time.sleep(.45)
    started = time.time()
    sim('launch', '--terminate-running-process', DEVICE, APP)
    frames = {}
    while time.time() - started < 32:
        time.sleep(.08)
        if not state.exists() or state.stat().st_mtime < started:
            continue
        line = state.read_text().split()
        if len(line) < 5:
            continue
        stage = line[0]
        if stage == 'done':
            break
        if stage in frames and stage != 'opening':
            continue
        if stage == 'opening':
            stage += str(len(frames))
        data = sim('io', DEVICE, 'screenshot', '--type=png', '-')
        x, y, r, b = map(lambda p: round(float(p)), line[1:])
        arr = np.asarray(Image.open(io.BytesIO(data)).convert('RGB'), dtype=np.int16)
        if not frames:
            print('dark', dark, 'bounds', line[1:], 'pixels', arr.shape, flush=True)
        frames[stage] = arr[y-28:b+150, :, :]
    if not {'before', 'covered', 'hidden', 'control', 'after'} <= set(frames):
        raise RuntimeError(f'Incomplete probe {list(frames)}')
    if (frames['covered'][55, arr.shape[1]//2, 0] < 100) != dark:
        raise RuntimeError('Simulator theme did not match the sample')
    y, b = 28, b-y+28
    for stage, arr in frames.items():
        # Exclude grid gaps and floating corner controls from the horizontal scan.
        center = arr[:, arr.shape[1]//2-135:arr.shape[1]//2+135, :]
        line = np.median(center, axis=1)
        vertical = np.median(arr[y+17:b-17], axis=0)
        values = []
        for strip, pos in [(line, y), (line, b), (vertical, x), (vertical, r)]:
            region = strip[pos-7:pos+8]
            values.append(int(np.max(np.ptp(region, axis=0))))
        print(stage, 'range T B L R', values, 'center', line[(y+b)//2].tolist())
        if stage in ('covered', 'hidden') and any(values):
            raise AssertionError(f'Unexpected seam in {stage}: {values}')
        if stage == 'control' and not all(values[i] for i in (0, 2, 3)):
            raise AssertionError('Control did not reproduce the old edge')
    restored = np.abs(frames['before'][y:b, x:r] - frames['after'][y:b, x:r])
    print('composer before/after p99 and max', np.percentile(restored, 99), restored.max())
    for stage in ['covered', 'control']:
        delta = np.max(np.abs(frames[stage] - frames['hidden']), axis=2)
        refs = [delta[y-4:y+5, x+110:r-110], delta[b-4:b+5, x+110:r-110],
                delta[y+8:b-8, x-4:x+5], delta[y+8:b-8, r-4:r+5]]
        print(stage, 'vs hidden, changed pixels and max delta T B L R',
              [(int(np.count_nonzero(v)), int(v.max())) for v in refs], flush=True)
        centerline = np.median(delta[:, 535:755], axis=1)
        print('horizontal boundaries, y relative to top and delta', [(int(n+1-y), int(centerline[n+1]-centerline[n])) for n in np.where(np.diff(centerline) != 0)[0]][:20])
        print('vertical boundaries, x and delta', [(int(n+1), int(delta[y+48, n+1]-delta[y+48,n])) for n in np.where(np.diff(delta[y+48]) != 0)[0]][:20])


if __name__ == '__main__':
    previous = sim('ui', DEVICE, 'appearance').decode().strip()
    try:
        for theme in sys.argv[2:]:
            measure(theme == 'dark')
    finally:
        sim('ui', DEVICE, 'appearance', previous)
