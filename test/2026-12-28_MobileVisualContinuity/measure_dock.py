"""Measure final composite glyphs in the 402pt synthetic iOS menu fixture."""
from __future__ import annotations

import argparse
import json
import subprocess
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image


SCENES = {'home': 0, 'asta': 1, 'more': 2, 'returned': 0}


def measure(image: Path, selected: int) -> tuple[float, float, float]:
    with Image.open(image) as raster:
        pixels = np.asarray(raster.convert('L'))
    height, width = pixels.shape
    scale = width / 402
    if abs(height / scale - 874) > 2:
        raise ValueError(f'Expected a 402 x 874 test viewport, got {width} x {height}')
    top, bottom = height - round(66 * scale), height - round(12 * scale)
    background = np.median(pixels[top:bottom, :round(48 * scale)])
    ink = pixels[top:bottom] < 104 if background > 128 else pixels[top:bottom] > 155

    def middle(index: int) -> np.ndarray:
        x = round((201 + 81 * (index - 1)) * scale)
        half = round(13 * scale)
        return ink[:, x - half:x + half]

    # Use the other two stationary icons to establish the actual optical axis.
    others = [middle(i) for i in range(3) if i != selected]
    axis = int(round(np.mean([np.nonzero(icon)[0].mean() for icon in others])))
    half = round(21 * scale)
    window = middle(selected)[max(0, axis - half):axis + half]
    # A row of at least two points suppresses single-pixel glass highlights.
    rows = np.flatnonzero(window.sum(axis=1) >= 2 * scale)
    cols = np.flatnonzero(window.sum(axis=0) >= 2 * scale)
    if not rows.size or not cols.size:
        # A blurred glyph may never cross the fixed contrast threshold. Keep
        # the other scenes measurable, but never let this pass --check.
        return 0.0, 0.0, float(window.sum()) / scale ** 2
    extent = float(rows[-1] - rows[0] + 1) / scale
    breadth = float(cols[-1] - cols[0] + 1) / scale
    return breadth, extent, float(window.sum()) / scale ** 2


def analyze(result: Path, enforce: bool) -> None:
    with tempfile.TemporaryDirectory(prefix='dock-', dir=Path('build')) as tmp:
        root = Path(tmp) / 'attachments'
        subprocess.run(['xcrun', 'xcresulttool', 'export', 'attachments',
                        '--path', str(result), '--output-path', str(root),
                        '--test-id', 'GlassInteractions/testDockAndAttachment()'],
                       check=True, stdout=subprocess.DEVNULL)
        manifest = json.loads((root / 'manifest.json').read_text())
        found = set()
        for test in manifest:
            for item in test['attachments']:
                name = item['suggestedHumanReadableName'].lower()
                scene = next((label for label in SCENES if name.startswith(label)), None)
                if not scene:
                    continue
                found.add(scene)
                width, height, area = measure(root / item['exportedFileName'], SCENES[scene])
                print(f'{scene:8} width={width:.2f}pt height={height:.2f}pt ink={area:.2f}pt²')
                if enforce:
                    limit = 23 if scene == 'asta' else 19
                    if not (8 <= width <= limit and 8 <= height <= limit):
                        raise ValueError(f'{scene} extends outside the source template')
        if found != set(SCENES):
            raise ValueError(f'Incomplete synthetic dock scenes: {sorted(found)}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('result', type=Path)
    parser.add_argument('--check', action='store_true')
    options = parser.parse_args()
    analyze(options.result, options.check)
