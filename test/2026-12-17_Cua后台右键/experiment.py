"""Compare the three macOS builds on the same controlled NSMenu."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import time

from lab import (DRIVERS, Driver, Row, ask, check, control, current, display,
                 fixture, inside, metrics, report)


def trial(d: Driver, screen: Row, route: str) -> None:
    with fixture('target', screen['id']) as (target, initial):
        w = current(initial['pid'], initial['window'], 'org.astrion.test.MenuLab')
        check(inside(screen, w) and w['title'] == 'MenuLab Document', 'invalid_document')
        tree = d.tree(w, route == 'pixel')
        area, = [e for e in tree['elements'] if e.get('label') == 'MenuLabText417']
        point = (area['frame']['x'] + 21, area['frame']['y'] + 9)
        with control(w) as (front, probe), ThreadPoolExecutor(1) as pool:
            start = ask(probe, 'reset')
            check(start['above'] == 0 and not start['menu'] and start['separated'] != screen['primary'],
                  'missing_z_order_control')
            ask(target, 'reset')
            ask(front, 'reset')
            sent = pool.submit(d.right, w, tree, area, route, point)
            limit = time.monotonic() + 2
            while time.monotonic() < limit and not ask(probe)['menu']:
                if sent.done() and sent.result()['effect'] == 'refused':
                    break
                time.sleep(0.012)
            before = ask(target)
            ask(probe, 'pulse')
            time.sleep(0.09)
            after = ask(target)
            result = sent.result(timeout=5)
            items = []
            if after['open']:
                entries = d.tree(w)['elements']
                items = [e for e in entries if e['role'] == 'AXMenuItem' and
                         'MarkSelection417' in (e.get('title'), e.get('label'), e.get('name'))]
                if len(items) == 1 and items[0].get('element_token'):
                    d.call('click', dict(element_token=items[0]['element_token'],
                                         delivery_mode='background', post_action_wait='none'))
                    time.sleep(0.12)
            if ask(target)['open']:
                ask(target, 'cancel')
            time.sleep(0.24)
            end = ask(target)
            report(app='MenuLab', virtual=not screen['primary'], route=route, bounds=w['bounds'],
                   pid=w['pid'], window=w['id'], response=result, opened=end['opens'],
                   before=before['open'], after=after['open'], items=len(items), action=end['commits'],
                   closed=end['closes'], target_gains=end['gains'], **metrics(front, probe))
    time.sleep(0.35)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('driver', choices=DRIVERS)
    parser.add_argument('--screen', choices=['physical', 'virtual', 'both'], default='both')
    parser.add_argument('--route', choices=['ax', 'pixel', 'both'], default='both')
    parser.add_argument('--repeat', type=int, choices=range(1, 11), default=1)
    args = parser.parse_args()
    import os
    for mode in ('physical', 'virtual'):
        if args.screen not in ('both', mode):
            continue
        with display(mode == 'virtual') as monitor:
            os.environ.pop('CUA_LAB_CONTEXT_DISPLAY', None)
            if not monitor['primary']:
                os.environ['CUA_LAB_CONTEXT_DISPLAY'] = f"{monitor['id']}:{monitor['serial']}"
            with Driver(args.driver) as driver:
                for _ in range(args.repeat):
                    for method in ('pixel', 'ax'):
                        if args.route in (method, 'both'):
                            trial(driver, monitor, method)
