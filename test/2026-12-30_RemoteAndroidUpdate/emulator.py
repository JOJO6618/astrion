"""Exercise the app on the isolated RemoteQA AVD. Never target a physical device."""
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

ADB = ['adb', '-s', 'emulator-5586']


def shell(*args: str) -> str:
    return subprocess.check_output([*ADB, 'shell', *args], text=True).strip()


def nodes() -> dict[str, tuple[int, int]]:
    path = '/data/local/tmp/remote-qa.xml'
    shell('uiautomator', 'dump', path)
    tree = ET.fromstring(shell('cat', path))
    labels = {}
    for node in tree.iter('node'):
        label = node.get('content-desc') or node.get('text')
        if label:
            x1, y1, x2, y2 = map(int, re.findall(r'\d+', node.get('bounds', '')))
            labels[label] = ((x1 + x2) // 2, (y1 + y2) // 2)
    return labels


if __name__ == '__main__':
    avd = subprocess.check_output([*ADB, 'emu', 'avd', 'name'], text=True)
    if avd.splitlines()[0].strip() != 'RemoteQA':
        raise RuntimeError('Run on RemoteQA only')
    for label in sys.argv[1:]:
        if label == 'BACK':
            shell('input', 'keyevent', '4')
        else:
            labels = nodes()
            if label not in labels:
                raise RuntimeError(list(labels))
            x, y = labels[label]
            shell('input', 'tap', str(x), str(y))
        time.sleep(.55)
    print(list(nodes()))
