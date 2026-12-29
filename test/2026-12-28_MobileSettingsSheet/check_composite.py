"""Compare real simulator pixels with the bounds from composite_probe.dart."""
from pathlib import Path
import sys
from PIL import Image


def check(path: Path, light: bool) -> bool:
    lines = path.with_suffix('.txt').read_text().splitlines()
    phase, dpr, status = lines[0].split()
    assert status == 'completed'
    scale = float(dpr)
    image = Image.open(path).convert('L')
    controls = 0
    missing = []
    values = {}
    for line in lines[1:]:
        title, *coords = line.split('|')
        x, y, width, height = map(float, coords)
        if title == 'UIKit':
            controls += 1
        elif title not in ('任务通知', '在底部固定 Agent', '外观', '应用图标', '语言',
                            '完成后折叠工作过程', '减弱动态效果', '触感反馈', '设置'):
            continue
        # Exclude rows crossing the fixed header and bottom clip.
        if title != '设置' and (y < image.height / scale * .11 + 70 or
                                y + height > image.height / scale - 45):
            continue
        crop = image.crop(tuple(round(v * scale) for v in (x, y, x + width, y + height)))
        name = title if title != 'UIKit' else f'Switch{controls}'
        hist = crop.histogram()
        low, high = crop.getextrema()
        if title == 'UIKit':
            count = high - low
        else:
            # A solid dark area must not count as a label in a light run.
            ink = sum(hist[:150]) if light else sum(hist[135:])
            count = ink if high - low >= 55 and ink < .8 * crop.width * crop.height else 0
        values[name] = count
        if count < 50:
            missing.append(name)
    width, height = image.size
    x, y = width - round(52 * scale), round(.11 * height + 36 * scale)
    r = round(10 * scale)
    close = image.crop((x - r, y - r, x + r, y + r))
    low, high = close.getextrema()
    if high - low < 55:
        missing.append('close')
    print(path.parent.name, phase, values, 'missing', missing)
    assert controls == 5 and len(values) >= 6
    return not missing


if __name__ == '__main__':
    results = [check(Path(arg), '--light' in sys.argv) for arg in sys.argv[1:] if arg != '--light']
    sys.exit(0 if results and all(results) else 1)
