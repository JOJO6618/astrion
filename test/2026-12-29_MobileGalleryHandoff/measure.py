"""Record only the synthetic handoff probe and inspect its grid in display pixels."""
import csv
import os
import signal
import subprocess
import sys
import time
from pathlib import Path

import av
import numpy as np

SIM = os.environ.get('SIMULATOR_ID', '')
APP = 'com.cyjai.astrion.astrionMobile'
REPORT = 'attachment-handoff.csv'


def container(kind: str) -> Path:
    return Path(subprocess.check_output(
        ['xcrun', 'simctl', 'get_app_container', SIM, APP, kind], text=True
    ).strip())


def record(path: Path) -> None:
    if not SIM:
        raise SystemExit('Set SIMULATOR_ID to the dedicated test simulator UDID.')
    kernel = container('app') / 'Frameworks/App.framework/flutter_assets/kernel_blob.bin'
    assert REPORT.encode() in kernel.read_bytes()
    output = container('data') / 'tmp' / REPORT
    start = time.time()
    subprocess.run(['xcrun', 'simctl', 'launch', '--terminate-running-process', SIM, APP], check=True)
    while not (output.exists() and output.stat().st_mtime >= start and output.read_text() == 'starting'):
        if time.time() - start > 12:
            raise TimeoutError('probe did not start')
        time.sleep(.1)
    time.sleep(1)
    process = subprocess.Popen(['xcrun', 'simctl', 'io', SIM, 'recordVideo', '--codec=h264', str(path)])
    try:
        for _ in range(180):
            report = output.read_text()
            if report.startswith('failed') or report.endswith('done\n'):
                break
            time.sleep(.1)
    finally:
        process.send_signal(signal.SIGINT)
        process.wait(timeout=15)
    assert report.endswith('done\n'), report[:120]
    rows = list(csv.DictReader(report.splitlines()[:-1]))
    for batch in ('1', '3', '0'):  # Camera is the final batch.
        seq = [r for r in rows if r['batch'] == batch]
        assert len(seq) >= 5, f'no usable samples for batch {batch}'
        error = np.hypot(float(seq[-1]['x']) - float(seq[-1]['goalX']),
                         float(seq[-1]['y']) - float(seq[-1]['goalY']))
        print('batch', batch, len(seq), 'frames, landing error', error)
        assert error < 1
        for row in seq:
            fading = float(row['progress']) < 110 / 410
            assert (row['glass'] == 'true') == fading, row


def inspect(path: Path) -> None:
    previous = None
    with av.open(str(path)) as video:
        for frame in video.decode(video=0):
            if not (3.4 < frame.time < 5.2 or 7.4 < frame.time < 9.3 or 10.8 < frame.time < 13.4):
                continue
            gray = frame.to_ndarray(format='gray')
            h, w = gray.shape
            # Stay to the right of the first existing attachment as it rises
            # underneath the unselected tile in the second row, left column.
            y = int(h - w * .891)
            x = int(w * .293)
            level = int(np.median(gray[y-8:y+8, x-9:x+9]))
            if previous is None or abs(level - previous) >= 4:
                print(round(frame.time, 3), 'reference luma', level)
                previous = level


if __name__ == '__main__':
    clip = Path(sys.argv[1])
    if not clip.exists():
        record(clip)
    inspect(clip)
