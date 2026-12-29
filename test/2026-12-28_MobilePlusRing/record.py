"""Record one existing UI test, targeting only the disposable ring simulator."""
import json
from pathlib import Path
import signal
import subprocess
import sys
import time


def run(device: str, case: str, tag: str) -> None:
    devices = json.loads(subprocess.check_output(['xcrun', 'simctl', 'list', 'devices', 'booted', '--json']))['devices']
    assert any(d['udid'] == device and d['name'] == 'Astrion-PlusRing-1228-0435'
               for group in devices.values() for d in group)
    with Path(tag + '.log').open('x') as log:
        video = subprocess.Popen(['xcrun', 'simctl', 'io', device, 'recordVideo', '--codec=h264', tag + '.mov'])
        try:
            time.sleep(0.6)
            result = subprocess.run(['xcodebuild', '-project', 'RingTests.xcodeproj', '-scheme', 'RingTests',
                                     '-destination', 'platform=iOS Simulator,id=' + device,
                                     '-derivedDataPath', 'dd', '-parallel-testing-enabled', 'NO',
                                     '-only-testing:RingTests/PlusTest/test' + case, 'test-without-building'],
                                    stdout=log, stderr=subprocess.STDOUT, timeout=110)
        finally:
            if video.poll() is None:
                video.send_signal(signal.SIGINT)
            video.wait(timeout=15)
    print('\n'.join(line for line in Path(tag + '.log').read_text().splitlines()
                    if any(word in line for word in ('failed', 'passed', 'error:', 'dismiss', 'keyboard-hidden')))[-1300:])
    result.check_returncode()


if __name__ == '__main__':
    run(*sys.argv[1:])
