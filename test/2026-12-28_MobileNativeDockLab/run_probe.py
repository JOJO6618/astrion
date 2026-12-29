"""Record an isolated UIKit fixture on a booted, disposable iOS 26 simulator."""
from __future__ import annotations

import argparse
import json
import os
import plistlib
import re
import shutil
import signal
import subprocess
import tempfile
import uuid
from pathlib import Path

HERE = Path(__file__).resolve().parent
MOBILE = HERE.parents[1] / 'mobile'
BUILD = MOBILE / 'build'
ASSETS = BUILD / 'ios-sim/Build/Products/Debug-iphonesimulator/Runner.app/Assets.car'
SCHEME = 'LensTests'


def simctl(*args: str) -> str:
    return subprocess.check_output(['xcrun', 'simctl', *args], text=True).strip()


def compile_fixture(
    directory: Path, identifier: str, *, scene: Path = HERE / 'Scene.swift',
    extra_sources: tuple[Path, ...] = (),
) -> Path:
    app = directory / 'LensSample.app'
    app.mkdir()
    source = (MOBILE / 'ios/Runner/NativeMenus.swift').read_text(encoding='utf-8')
    glyph = re.search(r'enum NativeGlyph\b.*?\n}', source, re.DOTALL)
    if not glyph:
        raise ValueError('NativeGlyph has moved. Check the template loader before running.')
    loader = directory / 'Glyph.swift'
    loader.write_text('import UIKit\n' + glyph[0] + '\n', encoding='utf-8')
    sdk = subprocess.check_output(
        ['xcrun', '--sdk', 'iphonesimulator', '--show-sdk-path'], text=True
    ).strip()
    subprocess.run([
        'xcrun', 'swiftc', '-sdk', sdk, '-target', 'arm64-apple-ios26.0-simulator',
        '-swift-version', '5', '-parse-as-library', '-module-name', 'LensSample', '-D', 'DOCK_PROBE',
        loader, MOBILE / 'ios/Runner/LensTabBar.swift', *extra_sources, scene, '-o', app / 'LensSample',
    ], check=True)
    shutil.copyfile(ASSETS, app / 'Assets.car')
    (app / 'Info.plist').write_bytes(plistlib.dumps({
        'CFBundleName': 'LensSample', 'CFBundleExecutable': 'LensSample',
        'CFBundleIdentifier': identifier, 'CFBundlePackageType': 'APPL',
        'CFBundleVersion': '1', 'CFBundleShortVersionString': '1.0',
        'CFBundleInfoDictionaryVersion': '6.0', 'UILaunchScreen': {},
        'CFBundleSupportedPlatforms': ['iPhoneSimulator'], 'UIDeviceFamily': [1],
        'MinimumOSVersion': '26.0', 'LSRequiresIPhoneOS': True, 'UIUserInterfaceStyle': 'Light',
    }))
    return app


def prepare_tests(
    directory: Path, identifier: str, simulator: str, *, gestures: Path = HERE / 'Gestures.swift',
) -> list[str]:
    source = gestures.read_text(encoding='utf-8')
    (directory / 'Gestures.swift').write_text(source.replace('@REF@', identifier), encoding='utf-8')
    ruby = os.environ.get('RUBY', '/opt/homebrew/opt/ruby/bin/ruby')
    env = os.environ.copy()
    env.setdefault('GEM_HOME', '/opt/homebrew/opt/cocoapods/libexec')
    subprocess.run([ruby, HERE / 'project.rb', SCHEME, identifier + '.tests'],
                   cwd=directory, check=True, env=env)
    cmd = ['xcodebuild', '-quiet', '-project', str(directory / f'{SCHEME}.xcodeproj'),
           '-scheme', SCHEME, '-destination', f'platform=iOS Simulator,id={simulator}',
           '-derivedDataPath', str(directory / 'dd'), '-parallel-testing-enabled', 'NO']
    subprocess.run(cmd + ['build-for-testing'], check=True)
    return cmd


def check_changes(report: str) -> None:
    changes = [[] for _ in range(6)]
    settled = [None] * 6
    for line in report.splitlines():
        if line.startswith('bar '):
            _, row, _, active, _, hidden, _, _ = line.split()
            settled[int(row)] = int(active)
            if int(row) and not int(hidden):
                raise ValueError(f'No full-width backdrop was identified in row {row}')
        else:
            row, selected, _ = line.split()
            changes[int(row)].append(int(selected))
    expected = [[2], [2, 0, 1], [2, 0, 1], [2, 0, 1], [2, 0, 1], [3]]
    if changes != expected:
        raise ValueError(f'Unexpected selection events: {changes}')
    if settled != [events[-1] for events in expected]:
        raise ValueError(f'Unexpected active tabs: {settled}')


def run(simulator: str) -> None:
    devices = json.loads(simctl('list', 'devices', 'booted', '--json'))['devices']
    if not any(d['udid'] == simulator and d['name'] == 'AstrionMobileTests'
               for runtime, group in devices.items() if '.iOS-26-' in runtime for d in group):
        raise SystemExit('Select the booted AstrionMobileTests iOS 26 simulator (402 × 874 pt).')
    if not ASSETS.is_file():
        raise SystemExit('Build the iOS simulator assets first. See README.md.')
    identifier = 'com.cyjai.astrion.simulator.lensprobe' + uuid.uuid4().hex[:12]
    output = Path(tempfile.mkdtemp(dir=BUILD, prefix='lens-run-'))
    print('Output', output.relative_to(MOBILE), flush=True)
    with tempfile.TemporaryDirectory(dir=BUILD, prefix='lens-work-') as work:
        app = compile_fixture(Path(work), identifier)
        command = prepare_tests(Path(work), identifier, simulator)
        simctl('install', simulator, str(app))
        try:
            recorder = subprocess.Popen([
                'xcrun', 'simctl', 'io', simulator, 'recordVideo', '--codec=h264',
                str(output / 'video.mov'),
            ])
            try:
                with (output / 'test.log').open('x', encoding='utf-8') as log:
                    subprocess.run(command + ['test-without-building'], stdout=log,
                                   stderr=subprocess.STDOUT, check=True, timeout=115)
            finally:
                recorder.send_signal(signal.SIGINT)
                recorder.wait(timeout=20)
            if not (output / 'video.mov').stat().st_size:
                raise RuntimeError('Empty simulator recording')
            container = Path(simctl('get_app_container', simulator, identifier, 'data'))
            report = output / 'lens-report.txt'
            shutil.copyfile(container / 'tmp/lens-report.txt', report)
            check_changes(report.read_text(encoding='utf-8'))
            print('Verified all 14 selections. Inspect the composite separately.')
        finally:
            simctl('uninstall', simulator, identifier)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('simulator', help='UDID of the dedicated test simulator')
    run(parser.parse_args().simulator)
