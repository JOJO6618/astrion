"""Compare two launch orders for the same model sheet, using the original top-edge detector."""
from __future__ import annotations

import re
import sys
from pathlib import Path
from statistics import median

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / '2026-12-29_MobileModelLayers'))
from measure import sheet_steps


def compare(root: Path) -> None:
    results = {'menu': [], 'direct': []}
    for kind, order in [('Menu', 'mddm'), ('Composer', 'dmmd')]:
        folder = root / kind
        lines = (folder / 'events.txt').read_text().splitlines()
        frames = sheet_steps(folder / 'sample.mp4')
        pending_menu = False
        count = 0
        for pos, line in enumerate(lines):
            if line.startswith('menu '):
                if pending_menu or 'closed=' not in line:
                    raise ValueError(f'Unexpected menu event in {folder}')
                pending_menu = True
            if ' firstMs=' not in line:
                continue
            name = 'menu' if pending_menu else 'direct'
            pending_menu = False
            fields = dict(re.findall(r'(\w+)=([-0-9.]+)', line))
            if (name[0] != order[count] or int(fields['id']) != count + 1
                    or float(fields['px']) != 530 or float(fields['entered']) < 0):
                raise ValueError(f'Unexpected route in {folder}: {line}')
            incoming = lines[pos + 1]
            if not incoming.startswith('in ') or any(
                float(row.split(',')[-1]) != 0 for row in incoming.split()[1:]
            ):
                raise ValueError(f'Missing samples or visible keyboard in {folder}')
            jump, steps = frames[count]
            if abs(steps[-1] - 265) > 5:
                raise ValueError(f'Unexpected recorded height in {folder}')
            layout = float(fields['maxIn'])
            results[name].append((layout, jump))
            print(kind, count + 1, name, f'layout={layout:.1f}% video={jump:.1%}', steps)
            count += 1
        if count != 4 or pending_menu:
            raise ValueError(f'Incomplete run in {folder}')
    for name, samples in results.items():
        layout, video = zip(*samples)
        print(root.name, name, f'median layout={median(layout):.1f}% video={median(video):.1%}')


if __name__ == '__main__':
    if len(sys.argv) < 2:
        raise SystemExit('Pass one or more paired sample directories')
    for directory in sys.argv[1:]:
        compare(Path(directory))
