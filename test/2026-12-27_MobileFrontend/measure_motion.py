"""Compare selected landmarks in local render captures with the supplied 30 fps screen recording.

Decode into memory only. The report contains numeric landmarks; no reference frames.
"""
import argparse
import json
from pathlib import Path
import subprocess

import cv2
import numpy as np


def read_frames(reference: Path, seconds: float, count: int):
    raw = subprocess.check_output([
        'ffmpeg', '-loglevel', 'error', '-ss', str(seconds - .002),
        '-i', str(reference), '-frames:v', str(count), '-an', '-pix_fmt', 'bgr24',
        '-fps_mode', 'passthrough', '-f', 'rawvideo', 'pipe:1',
    ])
    return np.frombuffer(raw, np.uint8).reshape(count, 1280, 592, 3)


def landmark(pixels, kind):
    b, g, r = [c.astype('int16') for c in cv2.split(pixels)]
    rows, cols = np.indices(g.shape)
    if kind == 'send':
        # The two glyphs are isolated between the header and composer.
        mask = (r < 83) & (g < 150) & (b < 210)
        mask &= (rows >= 160) & (rows < 665) & (cols >= 170)
        y, x = np.where(mask)
        return [int(np.rint(np.median(v))) for v in (x, y)] if x.size else None
    if kind == 'sidebar':
        # Include only the two characters in the Chats section header.
        mask = (r < 145) & (g < 159) & (rows >= 385) & (rows < 438) & (cols < 115)
        y, x = np.where(mask)
        return [int(x.min()), int(y.min())] if x.size else None
    if kind == 'focus':
        # A connected component avoids confusing keyboard legends with "+".
        mask = (r < 100) & (g < 108) & (b < 121)
        area = np.ascontiguousarray(mask[664:1175, 24:82], dtype='uint8')
        _, _, stats, _ = cv2.connectedComponentsWithStats(area)
        for left, top, width, height, size in stats[1:]:
            if 20 <= width <= 26 and 20 <= height <= 26 and 70 < size < 215:
                return [int(left + 24), int(top + 664)]
        return None
    if kind == 'sent':
        blue = (b > 245) & (b - r > 15) & (cols >= 300) & (rows > 150) & (rows < 260)
        y, x = np.where(blue)
        return [int(x.min()), int(y.min()), int(x.max()), int(y.max())] if x.size else None
    raise ValueError(kind)


def compare(reference: Path, renders: Path, kind: str, start: float, count: int) -> dict:
    rows = []
    for i, src in enumerate(read_frames(reference, start, count)):
        tag = kind if count == 1 else f'{kind}_{i:02d}'
        output = cv2.imread(str(renders / f'{tag}.png'))
        if output is None or output.shape != src.shape:
            raise ValueError(f'Missing or wrong resolution: {tag}')
        target = landmark(src, kind)
        actual = landmark(output, kind)
        row = {'s': round(start + i / 30, 4), 'ref': target, 'render': actual}
        if target and actual:
            row['error'] = [b - a for a, b in zip(target, actual)]
        rows.append(row)
    errors = np.array([r['error'] for r in rows if 'error' in r])
    if len(errors) == 0:
        raise RuntimeError(f'No measurable frames for {kind}')
    return {
        'measured': len(errors), 'frames': count,
        'mean_absolute_px': np.abs(errors).mean(0).round(2).tolist(),
        'maximum_absolute_px': np.abs(errors).max(0).tolist(),
        'data': rows,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('reference', type=Path)
    parser.add_argument('renders', type=Path)
    parser.add_argument('report', type=Path)
    args = parser.parse_args()
    result = {}
    for kind, start, count in [('focus', 31 + 20/30, 12), ('send', 37 + 13/30, 16),
                               ('sent', 38.5, 1), ('sidebar', 2.9, 12)]:
        series = compare(args.reference, args.renders, kind, start, count)
        result[kind] = series
        print(kind, series['measured'], '/', count, 'MAE', series['mean_absolute_px'],
              'MAX', series['maximum_absolute_px'])
    args.report.write_text(json.dumps(result, indent=2) + '\n', encoding='utf-8')


if __name__ == '__main__':
    main()
