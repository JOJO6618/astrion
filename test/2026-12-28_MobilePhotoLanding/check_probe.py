"""Check simulator geometry without capturing any screen content."""
import csv
from pathlib import Path
import sys


def check(path: Path) -> None:
    lines = path.read_text().splitlines()
    assert lines[-1] == 'done', lines[-1]
    rows = list(csv.DictReader(lines[:-1]))
    frames = [r for r in rows if r['lower'] and r['upper']]
    assert len(frames) >= 5
    goal = float(rows[-1]['slot'])
    height = float(rows[-1]['shown'])
    assert height > 0
    assert any(float(r['target'] or 0) > float(r['shown']) + 1 for r in frames)
    lead = [r for r in frames if float(r['progress']) <= 70 / 410]
    print('frames', len(frames), 'keyboard', height, 'slot', goal, 'scale frames', len(lead))
    assert len(lead) >= 2 and float(lead[-1]['width']) < float(lead[0]['width'])
    for name in ['lower', 'upper']:
        y = [float(r[name]) for r in frames]
        direction = 1 if goal > y[0] else -1
        reverse = sum(max(0, (a - b) * direction) for a, b in zip(y, y[1:]))
        screen = float(sys.argv[2])
        room = [screen - float(r['shown']) - float(r['width']) / 2 for r in frames]
        clearance = min(b - a for a, b in zip(y, room))
        # During scale-only motion the center may rise just enough to remain visible.
        expected = y[0]
        for i in range(len(lead)):
            expected = min(expected, room[i] - 4)
            assert abs(y[i] - expected) < .1, (name, i, y[i], expected)
        print(name, 'start', round(y[0], 2), 'clearance', round(clearance, 3),
              'reverse', round(reverse, 3), 'end error', round(abs(y[-1] - goal), 3))
        assert clearance >= 3.99 and reverse < .2 and abs(y[-1] - goal) < 2


if __name__ == '__main__':
    check(Path(sys.argv[1]))
