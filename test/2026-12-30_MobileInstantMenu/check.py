"""Verify selected and cancelled iOS 26 menus against entry_probe.dart traces."""
from __future__ import annotations

import argparse
from pathlib import Path
import re


def check(path: Path, order: str) -> None:
    menu = None
    count = 0
    for line in path.read_text().splitlines():
        if not line.startswith('menu ') and ' firstMs=' not in line:
            continue
        fields = dict(re.findall(r'(\w+)=([-0-9.]+)', line))
        if line.startswith('menu '):
            if menu is not None:
                raise ValueError(f'Unpaired menus in {path}')
            menu = fields
            continue
        if count >= len(order) or int(fields['id']) != count + 1:
            raise ValueError(f'Unexpected sheet in {path}: {line}')
        source = order[count]
        count += 1
        if not 0 < float(fields['firstMs']) < float(fields['entered']):
            raise ValueError(f'Missing sheet animation in {path}: {line}')
        if source == 'd':
            if menu is not None:
                raise ValueError(f'Unexpected menu before direct entry {count}')
            continue
        if menu is None:
            raise ValueError(f'Missing menu for entry {count}')
        opened, closing, closed = (int(menu[key]) for key in ('opened', 'closing', 'closed'))
        push = int(fields['epoch'])
        if not opened < closing <= closed <= push:
            raise ValueError(f'Incorrect order in {path}: {menu}, {line}')
        duration = (closed - closing) / 1000
        # The cancellation fixture taps outside, then opens via the composer.
        # Its native dismissal must retain the spring instead of becoming instant.
        if (source == 'c') != (duration >= 100):
            raise ValueError(f'Unexpected dismissal in {path}: {duration} ms')
        print(path.parent.name, count, source, f'close={duration:.3f}ms',
              f'closed_to_push={(push - closed) / 1000:.3f}ms')
        menu = None
    if count != len(order) or menu is not None:
        raise ValueError(f'Incomplete trace in {path}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('events', type=Path)
    parser.add_argument('order', choices=('mddm', 'dmmd', 'mmmm', 'mdm', 'c'),
                        help='m = selected, d = direct, c = cancelled before composer tap')
    args = parser.parse_args()
    check(args.events, args.order)
