"""Bracket a click during Word menu tracking with identical clicks without a menu."""
import argparse
import os
import time

from contention import system_click
from lab import (Channel, DRIVERS, LAB, Driver, Row, ask, check, control, display,
                 metrics, report)
from word import close_ui, document, placed, probe

DRIVERS['early'] = LAB / 'cua-driver-early'


def left(front: Channel, panel: Row) -> tuple[int, int]:
    before = ask(front)
    check(before['front'] and before['key'] and not before['pointerMoved'], 'operator_moved')
    rc = system_click(panel, 'click')
    time.sleep(0.32)
    return rc, ask(front)['pulse'] - before['pulse']


def test_menu(d: Driver, w: Row, mode: str) -> None:
    state = probe(w, 'select')
    check(state.get('selected') and 'point' in state, 'selection')
    tree = d.tree(w, True)
    area, = [e for e in tree['elements'] if e['role'] == 'AXTextArea' and
             'Astrion MenuLab 417' in e.get('value', '')]
    with control(w) as (front, watch):
        panel = ask(front)
        if mode == 'system':
            check(system_click(panel, 'place') == 0, 'placement')
            time.sleep(0.7)
        with Channel([str(LAB / 'FocusMeter'), str(panel['pid']), str(w['pid'])]) as key:
            check(key.receive()['okNow'], 'key_not_owned')
            time.sleep(0.15)
            ask(front, 'reset')
            pre = left(front, panel) if mode == 'system' else None
            if pre is not None and pre != (0, 1):
                report(excluded='pre_control', pre=pre)
                return
            time.sleep(0.5)
            z = ask(watch, 'reset')
            check(z['above'] == 0 and z['separated'] and not z['menu'], 'not_separate')
            check(ask(front, 'reset')['key'] and ask(key, 'reset')['okNow'], 'focus_changed')
            during, font, verified = None, None, False
            try:
                result = d.right(w, tree, area, 'pixel', tuple(state['point']))
                for _ in range(25):
                    if ask(watch)['menu'] or result['error']:
                        break
                    time.sleep(0.02)
                opened = probe(w)
                key_open = ask(key)
                if opened['menus'] == 1:
                    if mode == 'system':
                        during = left(front, panel)
                    elif mode == 'pid':
                        sent = ask(watch, 'pulse')['events']
                        time.sleep(0.32)
                        during = (0 if sent == 1 else 1, ask(front)['pulse'])
                    else:
                        time.sleep(0.32)
                after = probe(w)
                key_after = ask(key)
                if after['fonts'] == 1 and ask(front)['front']:
                    font = probe(w, 'font')['press']
                    for _ in range(7):
                        time.sleep(0.2)
                        if probe(w).get('fontDialog'):
                            verified = True
                            break
            finally:
                end = close_ui(w)
                time.sleep(0.5)
            stats = metrics(front, watch)
            stats.pop('sent')
            key_final = ask(key)
            post = left(front, panel) if mode == 'system' and not stats['moved'] else None
            report(app='Word', input=mode, response=result, pre=pre, during=during, post=post,
                   menu=opened['menus'], items=opened['items'], retained=after['menus'],
                   font_press=font, font_dialog=verified, selected=end.get('selected'),
                   closed=end['windows'] == 1 and not end['menuWindows'], key_open=key_open,
                   key_after=key_after, key_final=key_final, **stats)
            check(end['windows'] == 1 and not end['menuWindows'], 'cleanup')
    time.sleep(0.55)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('driver', choices=DRIVERS)
    parser.add_argument('modes', nargs='+', choices=['none', 'pid', 'system'])
    args = parser.parse_args()
    original = document()
    with display(True) as s:
        os.environ['CUA_LAB_CONTEXT_DISPLAY'] = f"{s['id']}:{s['serial']}"
        with Driver(args.driver) as driver, placed(driver, s, original) as win:
            for mode in args.modes:
                test_menu(driver, win, mode)
    check(original['bounds'] == document()['bounds'], 'restore')
