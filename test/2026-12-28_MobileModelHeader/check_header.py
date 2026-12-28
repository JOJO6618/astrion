"""Check the light MenuScene composite on an iPhone 15 Pro Max simulator."""

import sys
from pathlib import Path

from PIL import Image


def check(path: Path) -> bool:
    with Image.open(path) as image:
        if image.size != (1290, 2796):
            raise ValueError('Expected the portrait 430 × 932 pt fixture at 3x')
        gray = image.convert('L')
    # The fixture reports a 414 × 78 pt header at (8, 402). Sample the
    # controls separately to catch a missing button even if search is visible.
    counts = []
    for left, right in [(30, 310), (311, 355), (356, 400)]:
        region = gray.crop((left * 3, 424 * 3, right * 3, 468 * 3))
        counts.append(sum(region.histogram()[:170]))
    print(path.name, 'search, manage, close', counts)
    return all(100 < count < 10000 for count in counts)


if __name__ == '__main__':
    if len(sys.argv) < 2:
        raise SystemExit('Usage: python3 check_header.py <screenshot.png> ...')
    raise SystemExit(0 if all(check(Path(p)) for p in sys.argv[1:]) else 1)
