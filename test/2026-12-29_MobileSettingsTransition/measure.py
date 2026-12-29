"""Read final Simulator pixels in memory. No user conversations or saved images."""
import io
import os
from pathlib import Path
import subprocess
import sys
import time

from PIL import Image


def measure(device: str, entry: str) -> None:
    app = 'com.cyjai.astrion.astrionMobile'
    simctl = ['xcrun', 'simctl']
    root = subprocess.check_output([*simctl, 'get_app_container', device, app, 'data'], text=True)
    report = Path(root.strip()) / 'tmp/transition-stage.txt'
    start = time.time()
    subprocess.run([*simctl, 'launch', '--terminate-running-process', device, app],
                   env={**os.environ, 'SIMCTL_CHILD_ENTRY': entry}, check=True)
    counts = {}
    while time.time() - start < 30:
        if not report.exists() or report.stat().st_mtime < start:
            time.sleep(.08)
            continue
        stage = report.read_text().split(' ')[0]
        if stage == 'done':
            break
        if stage in ('', 'starting'):
            time.sleep(.08)
            continue
        pixels = subprocess.check_output([*simctl, 'io', device, 'screenshot', '-'], stderr=subprocess.DEVNULL)
        if not report.read_text().startswith(stage):
            continue
        frame = Image.open(io.BytesIO(pixels)).convert('RGB')
        assert frame.size == (1290, 2796), frame.size
        body = frame.crop((78, 560, 1212, 2380))
        gray = body.convert('L').histogram()
        ink = sum(gray[:140])
        white = sum(gray[254:])
        green = sum(body.getchannel('R').histogram()[:80]) - sum(body.getchannel('G').histogram()[:80])
        lower = sum(frame.crop((78, 2420, 1212, 2680)).convert('L').histogram()[:140])
        print(entry, stage, 'text', ink, 'white', white, 'switch', green, 'bottom', lower, flush=True)
        counts.setdefault(stage, []).append((ink, white, green))
    else:
        raise RuntimeError(f'probe timeout at {report.read_text() if report.exists() else "launch"}')
    for stage in ('push', 'pop', 'rest-push', 'rest-pop'):
        values = [sample[0] for sample in counts[stage]]
        print(entry, stage, 'frames', len(values), 'minimum', min(values), 'blank', values.count(0))
        if stage in ('push', 'pop'):
            assert len(values) >= 4, 'Insufficient transition samples'
        else:
            assert min(sample[2] for sample in counts[stage]) > 10000, 'Missing switches'
        assert min(values) > 18000, 'Missing Flutter text'
        assert min(sample[1] for sample in counts[stage]) > 1000000, 'Missing row backgrounds'


if __name__ == '__main__':
    measure(sys.argv[1], sys.argv[2])
