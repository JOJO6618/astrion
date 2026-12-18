"""Exercise the native context menu only on the lab RTF in a separate Word instance."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import hashlib
import json
import os
import subprocess
import time
from typing import Iterator

from lab import (DRIVERS, LAB, Driver, Row, ask, check, control, current, display,
                 inside, inventory, metrics, report)


def probe(w: Row, cmd: str = 'status', dialog: int = 0) -> Row:
    # During a modal transition Word can briefly stop answering AXDocument.
    # Retry only a read. Never reissue the menu command or dialog action.
    for _ in range(5 if cmd == 'status' else 1):
        row = json.loads(subprocess.check_output([LAB / 'WordProbe', str(w['pid']),
                         str(w['id']), cmd, str(dialog)], timeout=6))
        if row.get('error') != 'not_test_doc':
            break
        time.sleep(0.24)
    check('error' not in row, row.get('error', 'word_probe_failed'))
    return row


def fresh(w: Row) -> Row:
    return current(w['pid'], w['id'], 'com.microsoft.Word', w.get('instance'))


def move(d: Driver, w: Row, b: Row) -> Row:
    live = fresh(w)
    check(probe(live)['windows'] == 1, 'test_document_blocked')
    d.call('set_window_frame', dict(pid=live['pid'], window_id=live['id'], **b))
    for _ in range(15):
        time.sleep(0.12)
        live = fresh(w)
        if live['bounds'] == b:
            return live
    raise RuntimeError('test_frame_not_confirmed')


@contextmanager
def placed(d: Driver, screen: Row, original: Row) -> Iterator[Row]:
    w = fresh(original)
    if screen['primary']:
        check(inside(screen, w), 'wrong_display')
        yield w
        return
    try:
        dest = dict(w['bounds'], x=screen['work']['x'] + 230, y=screen['work']['y'] + 38)
        check(inside(screen, {'bounds': dest}), 'insufficient_work_area')
        live = move(d, w, dest)
        check(inside(screen, live), 'move_unconfirmed')
        yield live
    finally:
        if fresh(w)['bounds'] != w['bounds']:
            move(d, w, w['bounds'])
        report(restored=fresh(w)['bounds'] == w['bounds'], bounds=w['bounds'])


def close_ui(w: Row) -> Row:
    state = probe(w)
    if state['menus'] == 1 and state['windows'] == 1 and not state['active']:
        probe(w, 'cancelMenu')
        time.sleep(0.15)
    elif state.get('fontDialog'):
        probe(w, 'cancelFont', state['dialogID'])
        time.sleep(0.2)
    return probe(w)


def trial(d: Driver, w: Row, virtual: bool, route: str, choose: bool) -> None:
    initial = probe(w)
    check(initial['windows'] == 1 and not initial['active'] and not initial['menuWindows'], 'busy')
    state = probe(w, 'select')
    check(state.get('selected') and 'point' in state, 'selection_not_verified')
    point = tuple(state['point'])
    tree = d.tree(w, route == 'pixel')
    area, = [e for e in tree['elements'] if e['role'] == 'AXTextArea' and
             'Astrion MenuLab 417' in e.get('value', '')]
    with control(w) as (front, monitor), ThreadPoolExecutor(1) as pool:
        check(probe(w).get('selected') and ask(front)['front'], 'interrupted')
        ask(front, 'reset')
        start = ask(monitor, 'reset')
        check(start['above'] == 0 and not start['menu'] and start['separated'] == virtual,
              'no_control_overlap')
        job = pool.submit(d.right, w, tree, area, route, point)
        deadline = time.monotonic() + 2.0
        while time.monotonic() < deadline and not ask(monitor)['menu']:
            if job.done() and job.result()['error']:
                break
            time.sleep(0.015)
        opened, after, dialog, press = {}, {}, {}, None
        try:
            opened = probe(w)
            ask(monitor, 'pulse')
            time.sleep(0.1)
            after = probe(w)
            result = job.result(timeout=7)
            if choose and after['fonts'] == 1 and ask(front)['front']:
                press = probe(w, 'font').get('press')
                time.sleep(0.35)
                dialog = probe(w)
        finally:
            end = close_ui(w)
            time.sleep(0.25)
        report(app='Word', virtual=virtual, route=route, pid=w['pid'], window=w['id'],
               bounds=w['bounds'], point=point, response=result, before=opened, after=after,
               press=press, dialog=dialog, closed=end['windows'] == 1 and end['menuWindows'] == 0,
               selected_end=end.get('selected'), **metrics(front, monitor))
        check(end['windows'] == 1 and not end['menuWindows'], 'test_ui_not_closed')
    time.sleep(0.35)


def document() -> Row:
    win, = [w for w in inventory()['windows'] if w['onScreen'] and w['title'].startswith('MenuLab417')]
    w = fresh(win)
    check(probe(w).get('areas') == 1, 'test_doc_not_ready')
    return w


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument('driver', choices=DRIVERS)
    parser.add_argument('--screen', choices=['physical', 'virtual', 'both'], default='both')
    parser.add_argument('--route', choices=['pixel', 'ax', 'both'], default='both')
    parser.add_argument('--font', action='store_true')
    parser.add_argument('--repeat', type=int, choices=range(1, 9), default=1)
    args = parser.parse_args()
    path = LAB / 'MenuLab417.rtf'
    original, digest = document(), hashlib.sha256(path.read_bytes()).hexdigest()
    for mode in ('physical', 'virtual'):
        if args.screen not in ('both', mode):
            continue
        with display(mode == 'virtual') as s:
            if not s['primary']:
                os.environ['CUA_LAB_CONTEXT_DISPLAY'] = f"{s['id']}:{s['serial']}"
            with Driver(args.driver) as d, placed(d, s, original) as w:
                for _ in range(args.repeat):
                    for route in ('pixel', 'ax'):
                        if args.route in (route, 'both'):
                            trial(d, w, mode == 'virtual', route, args.font)
    check(fresh(original)['bounds'] == original['bounds'], 'restore_failed')
    check(hashlib.sha256(path.read_bytes()).hexdigest() == digest, 'file_changed')
    report(unchanged_file=True, restored=True)


if __name__ == '__main__':
    main()
