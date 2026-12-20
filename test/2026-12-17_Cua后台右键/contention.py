"""Measure transient key routing and a second, system-routed click during a real menu."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import os
import subprocess
import time
from typing import Iterator

from lab import (Channel, DRIVERS, LAB, Driver, Row, ask, check, control, current,
                 display, fixture, inside, metrics, report)
from word import close_ui, document, placed, probe


@contextmanager
def target(d: Driver, s: Row, word: bool) -> Iterator[tuple[Row, Channel | None]]:
    if word:
        with placed(d, s, document()) as w:
            yield w, None
    else:
        with fixture('target', s['id']) as (peer, t):
            yield current(t['pid'], t['window'], 'org.astrion.test.MenuLab'), peer


def system_click(panel: Row, action: str) -> int:
    return subprocess.run([LAB / 'SystemClick', str(panel['pid']), str(panel['window']), action],
                          timeout=3, check=False).returncode


def trial(d: Driver, s: Row, w: Row, peer: Channel | None, route: str, mode: str) -> None:
    check(inside(s, w), 'not_isolated')
    if not peer:
        state = probe(w, 'select')
        check(state.get('selected') and 'point' in state, 'missing_selection')
    tree = d.tree(w, route == 'pixel')
    area, = [e for e in tree['elements'] if e['role'] == 'AXTextArea' and
             'Astrion MenuLab 417' in e.get('value', '')]
    point = (area['frame']['x']+21, area['frame']['y']+9) if peer else tuple(state['point'])
    with control(w) as (front, watch), ThreadPoolExecutor(1) as pool:
        panel = ask(front)
        if mode == 'system':
            check(system_click(panel, 'place') == 0, 'stationary_point_unavailable')
            # Let the move and the preceding PID-targeted calibration settle.
            time.sleep(0.55)
            ask(front, 'reset')
            check(system_click(panel, 'click') == 0, 'control_hit_test_failed')
            time.sleep(0.45)
            check(ask(front)['pulse'] == 1, 'control_click_failed')
        with Channel([str(LAB / 'FocusMeter'), str(panel['pid']), str(w['pid'])]) as key:
            check(key.receive()['okNow'], 'invalid_key_owner')
            time.sleep(0.12)
            start = ask(watch, 'reset')
            check(start['above'] == 0 and start['separated'] and not start['menu'], 'bad_start_order')
            check(ask(front, 'reset')['key'] and ask(key, 'reset')['okNow'], 'focus_changed')
            job = pool.submit(d.right, w, tree, area, route, point)
            deadline = time.monotonic() + 1.65
            while time.monotonic() < deadline and not ask(watch)['menu']:
                if job.done() and job.result().get('error'):
                    break
                time.sleep(0.009)
            rc, chosen, exposed = None, False, 0
            try:
                before = ask(peer)['open'] if peer else probe(w)['menus'] > 0
                key_open = ask(key)
                if before and mode == 'system':
                    rc = system_click(panel, 'click')
                elif before and mode == 'pid':
                    rc = 0 if ask(watch, 'pulse')['events'] == 1 else 1
                time.sleep(0.12)
                after = ask(peer)['open'] if peer else probe(w)['menus'] > 0
                key_click = ask(key)
                if after and not peer:
                    menu = probe(w)
                    exposed = menu['items']
                    if menu['fonts'] == 1 and ask(front)['front']:
                        probe(w, 'font')
                        time.sleep(0.28)
                        chosen = probe(w).get('fontDialog', False)
                elif after and peer and job.done():
                    buttons = [e for e in d.tree(w)['elements'] if e['role'] == 'AXMenuItem'
                               and 'MarkSelection417' in (e.get('title'), e.get('label'), e.get('name'))]
                    exposed = len(buttons)
                    if len(buttons) == 1 and buttons[0].get('element_token'):
                        d.call('click', dict(element_token=buttons[0]['element_token'],
                                             delivery_mode='background', post_action_wait='none'))
                        time.sleep(0.12)
                        chosen = ask(peer)['commits'] == 1
                result = job.result(timeout=6)
            finally:
                if peer:
                    ask(peer, 'cancel')
                    time.sleep(0.12)
                    closed = not ask(peer)['open']
                else:
                    end = close_ui(w)
                    closed = end['windows'] == 1 and end['menuWindows'] == 0
            time.sleep(0.28)
            key_end = ask(key)
            measure = metrics(front, watch)
            measure['sent'] = int(rc == 0)
            report(app='MenuLab' if peer else 'Word', route=route, input=mode, response=result,
                   before=before, after=after, posted=rc, exposed=exposed, action=chosen, closed=closed,
                   key_open=key_open, key_click=key_click, key_end=key_end, **measure)
            check(closed, 'menu_not_cleaned_up')
    time.sleep(0.42)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('driver', choices=DRIVERS)
    parser.add_argument('--word', action='store_true')
    parser.add_argument('--route', choices=['pixel', 'ax'], default='pixel')
    parser.add_argument('--input', choices=['none', 'pid', 'system'], default='none')
    parser.add_argument('--repeat', type=int, choices=range(1, 9), default=1)
    args = parser.parse_args()
    with display(True) as screen:
        os.environ['CUA_LAB_CONTEXT_DISPLAY'] = f"{screen['id']}:{screen['serial']}"
        with Driver(args.driver) as driver:
            for _ in range(args.repeat):
                with target(driver, screen, args.word) as (win, proc):
                    trial(driver, screen, win, proc, args.route, args.input)
