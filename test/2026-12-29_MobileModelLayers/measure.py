"""Compare iOS simulator composites and menu-probe logs without resampling video."""
from __future__ import annotations

import argparse
from pathlib import Path
import re
from statistics import median
import subprocess


def pixels(path: Path, filters: str) -> list[str]:
    return ['ffmpeg', '-loglevel', 'fatal', '-i', str(path), '-vf', filters,
            '-fps_mode', 'passthrough', '-f', 'rawvideo', '-']


def labels(path: Path) -> None:
    # 430 x 932 pt, scale 3, light theme. Only the text, never the switches.
    data = subprocess.check_output(pixels(path, 'crop=190:270:90:2370,format=gray'))
    if len(data) != 190 * 270:
        raise ValueError('Expected a single still image')
    spans = []
    for top in (0, 147):
        rows = [row + 2370 for row in range(top, top + 110)
                if sum(v < 195 for v in data[row * 190:(row + 1) * 190]) >= 3]
        if not rows:
            raise ValueError(f'{path.name}: missing label')
        spans.append((rows[0], rows[-1], len(rows)))
    print(path.name, 'default / fast (first, last, ink rows)', spans)
    if min(s[2] for s in spans) < 41 or abs(spans[0][0] + 147 - spans[1][0]) > 2:
        raise ValueError(f'{path.name}: clipped or displaced label')


def times(path: Path) -> None:
    closing = closed = selected = None
    for line in path.read_text().splitlines():
        if line.startswith('menu '):
            values = dict(re.findall(r'(\w+)=(\d+)', line))
            closing, closed = int(values['closing']), int(values['closed'])
            selected = int(values['selected']) if 'selected' in values else None
        if ' firstMs=' not in line:
            continue
        fields = dict(re.findall(r'(\w+)=([0-9.]+)', line))
        epoch = int(fields['epoch'])
        first = float(fields['firstMs'])
        timing = 'direct'
        if closing is not None and closed is not None:
            timing = (f'close={(closed-closing)/1000:.1f} '
                      f'closed_to_push={(epoch-closed)/1000:.1f} '
                      f'closing_to_motion={(epoch-closing)/1000+first:.1f}')
        if selected is not None:
            timing += f' selected_to_motion={(epoch-selected)/1000+first:.1f}'
        print(path.name, fields['id'], timing, f'push_to_motion={first}',
              'layout_step=' + fields['maxIn'] + '%')
        closing = closed = selected = None


def handoff(path: Path) -> None:
    """Check four managed iOS menu selections, excluding direct/legacy taps."""
    lines = path.read_text().splitlines()
    menus = [line for line in lines if line.startswith('menu ')]
    routes = [line for line in lines if ' firstMs=' in line]
    if len(menus) != 4 or len(routes) != 4:
        raise ValueError('Expected exactly four menus and four sheets')
    last_close = 0
    for index, (menu, route) in enumerate(zip(menus, routes), 1):
        marks = [int(x) for x in re.findall(r'(?:opened|closing|closed)=(\d+)', menu)]
        opened, closing, closed = marks
        fields = dict(re.findall(r'(\w+)=([-0-9.]+)', route))
        push = int(fields['epoch'])
        first = push + round(float(fields['firstMs']) * 1000)
        end = push + round(float(fields['entered']) * 1000)
        if int(fields['id']) != index or not (
            last_close < opened <= push < closing <= first < end and first < closed
        ):
            raise ValueError(f'Incorrect handoff at sheet {index}: {menu} / {route}')
        last_close = closed
        print(path.parent.name, index, f'closing_to_motion={(first-closing)/1000:.1f} ms')


def sheet_steps(path: Path) -> list[tuple[float, list[int]]]:
    # Match MobileMenuHandoff's four light-theme sheets. A video frame can
    # cover multiple Flutter layouts. Keep decoded order, never infer FPS.
    width, height = 201, 437
    visible, resting = [], []
    filters = 'scale=201:437,format=gray,setpts=N/(30*TB)'
    with subprocess.Popen(pixels(path, filters), stdout=subprocess.PIPE) as proc:
        assert proc.stdout
        while frame := proc.stdout.read(width * height):
            if len(frame) != width * height:
                raise ValueError('Partial video frame')
            run = extent = 0
            for y in range(130, height):
                start = y * width + 32
                run = run + 1 if median(frame[start:start + 32]) > 252 else 0
                if run == 4:
                    extent = height - y + 3
                    break
            if 145 <= extent <= 280 and median(
                v for y in range(100, 142) for v in frame[y*width+22:y*width+50]
            ) < 214:
                resting.append(len(visible))
            visible.append(extent)
        if proc.wait():
            raise ValueError('Video decoding failed')
    groups: list[list[int]] = []
    for index in resting:
        if not groups or index - groups[-1][-1] > 8:
            groups.append([])
        groups[-1].append(index)
    events = [group for group in groups if len(group) >= 8]
    if len(events) != 4:
        raise ValueError(f'Expected four sheets, found {len(events)}')
    samples = []
    for event in events:
        target = int(median(visible[k] for k in event))
        start = event[0]
        while start and 0 < visible[start-1] < target+5:
            start -= 1
        steps = [0]
        for extent in visible[start:event[-1]+1]:
            if extent > steps[-1]+1:
                steps.append(extent)
            if extent >= target-2:
                break
        if abs(steps[-1]-target) > 4:
            raise ValueError('Lost top edge of sheet')
        jump = max(b-a for a, b in zip(steps, steps[1:]))
        samples.append((jump / target, steps))
    return samples


def video(path: Path) -> None:
    for number, (fraction, steps) in enumerate(sheet_steps(path)):
        print(path.name, number+1, ('context', 'model')[number % 2],
              f'frame_step={fraction:.1%}', steps)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    modes = {'labels': labels, 'times': times, 'video': video, 'handoff': handoff}
    parser.add_argument('mode', choices=modes)
    parser.add_argument('files', nargs='+', type=Path)
    args = parser.parse_args()
    for source in args.files:
        modes[args.mode](source)
