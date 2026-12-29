"""Measure UIKit's presentation layers throughout the late layout, including transient jumps."""
from __future__ import annotations

import argparse
import csv
import json
import re
import shutil
import subprocess
import sys
import tempfile
import uuid
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / '2026-12-28_MobileNativeDockLab'))
from run_probe import ASSETS, BUILD, MOBILE, compile_fixture, prepare_tests, simctl


def check(path: Path) -> None:
    with path.open(encoding='utf-8') as source:
        samples = list(csv.DictReader(source))
    errors = []
    for row, pitch, last in [(0, 81, 2), (1, 77, 3), (2, 81, 3), (3, 64, 3)]:
        data = [s for s in samples if int(s['row']) == row]
        if {int(s['selection']) for s in data} != set(range(5)):
            errors.append(f'row {row}: missing or duplicate selection')
            continue
        for selection, index in enumerate([1, last, 0, 0], 1):
            frames = [s for s in data if int(s['selection']) == selection]
            rest = [s for s in frames if 760 <= int(s['ms']) <= 1800]
            times = [760, *(int(s['ms']) for s in rest), 1800]
            prefix = f'row={row} selection={selection}'
            if len(rest) < 15 or max(b - a for a, b in zip(times, times[1:])) > 140:
                errors.append(f'{prefix}: missing samples in the late animation window')
                continue
            if any(int(s['index']) != index or abs(float(s['step']) - pitch) > 0.5 for s in rest):
                errors.append(f'{prefix}: wrong tab or pitch')
            expected = {'offsetX': 0, 'offsetY': 0, 'modelW': 66, 'modelH': 41,
                        'width': 66, 'height': 41, 'glassW': 66, 'glassH': 41,
                        'maskW': 66, 'maskH': 41}
            error, key, stamp = max((abs(float(s[k]) - v), k, s['ms'])
                                    for s in rest for k, v in expected.items())
            print(f'{prefix} samples={len(rest)} max error={error:.3f} pt ({key} at {stamp} ms)')
            if error > 1:
                errors.append(f'{prefix}: {key} deviated by {error:.3f} at {stamp} ms')
        # Capture the press preceding the drag, not just the selection callback.
        drag = [s for s in data if int(s['selection']) == 1 and int(s['ms']) > 1900]
        if not any(float(s['height']) > 47 and 10 < float(s['offsetX']) < pitch - 10 for s in drag):
            errors.append(f'row {row}: no expanded moving lens before release')
    if errors:
        raise AssertionError('\n'.join(errors))


def run(simulator: str, output: Path | None) -> None:
    if output is not None and output.exists():
        raise FileExistsError(output)
    devices = json.loads(simctl('list', 'devices', 'booted', '--json'))['devices']
    if not any(d['udid'] == simulator and d['name'] == 'AstrionMobileTests'
               for runtime, group in devices.items() if '.iOS-26-' in runtime for d in group):
        raise SystemExit('Select the dedicated, booted AstrionMobileTests iOS 26 simulator.')
    if not ASSETS.is_file():
        raise SystemExit('Build the simulator assets described in the native menu tests first.')
    identifier = 'com.cyjai.astrion.simulator.settlement' + uuid.uuid4().hex[:12]
    native = MOBILE / 'ios/Runner'
    base = re.search(r'class NativeSurface: UIView \{.*?\n}',
                     (native / 'NativeMaterials.swift').read_text(encoding='utf-8'), re.S)
    if not base:
        raise ValueError('Check the NativeSurface declaration before building the test.')
    with tempfile.TemporaryDirectory(prefix='AstrionDock-') as work:
        folder = Path(work)
        support = folder / 'Surface.swift'
        support.write_text('import UIKit\n' + base[0] + '\n', encoding='utf-8')
        app = compile_fixture(folder, identifier, scene=HERE / 'Scene.swift',
                              extra_sources=(support, native / 'GlassDock.swift'))
        command = prepare_tests(folder, identifier, simulator, gestures=HERE / 'Gestures.swift')
        simctl('install', simulator, str(app))
        try:
            subprocess.run(command + ['test-without-building'], timeout=180, check=True)
            container = Path(simctl('get_app_container', simulator, identifier, 'data'))
            if output is None:
                output = Path(tempfile.mkdtemp(prefix='dock-settlement-', dir=BUILD)) / 'frames.csv'
            with (container / 'tmp/settlement.csv').open('rb') as src, output.open('xb') as dest:
                shutil.copyfileobj(src, dest)
            print(output, flush=True)
        finally:
            simctl('uninstall', simulator, identifier)
    check(output)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument('--simulator', help='Dedicated simulator UDID')
    action.add_argument('--check', type=Path, help='Recheck a saved frames.csv')
    parser.add_argument('--output', type=Path, help='New file for the captured samples')
    args = parser.parse_args()
    if args.check:
        check(args.check)
    else:
        run(args.simulator, args.output)
