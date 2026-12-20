"""Serial groups with verified fixture cleanup and independent run records."""
import argparse
import os
import time

from actions import WORD
from sample import trial
from targets import (Channel, Driver, DRIVERS, Row, ask, check, display, fresh,
                     inventory, probe, report, target)


def close_word_panel(d: Driver, doc: Row, case: str) -> None:
    for _ in range(3):
        state = probe(doc)
        if state['windows'] == 1 and state['menuWindows'] == 0:
            return
        check(not state['dialogs'] and not state['active'], 'unexpected_dialog')
        live = fresh(doc)
        wins = [v for v in inventory()['windows'] if v['pid'] == live['pid'] and v['onScreen']
                and v['id'] != live['id']]
        expected = WORD[case.split('.')[0]][0].rstrip(':')
        if len(wins) == 1 and wins[0]['title'].rstrip(':') in (expected, '', '颜色', '字体颜色', '突出显示颜色'):
            d.call('press_key',dict(pid=live['pid'],window_id=wins[0]['id'],key='escape',delivery_mode='background'))
        elif state.get('menus') == 1:
            probe(doc,'cancelMenu')
        time.sleep(.4)
    check(probe(doc)['windows'] == 1, 'panel_still_open')


def observe(d: Driver, screen: Row, app: str, case: str, mode: str) -> Row:
    with target(d,screen,app,case) as (w,peer):
        try:
            cleanup = (lambda: close_word_panel(d, w, case)) if app == 'word' else None
            result = trial(d, w, peer, app, case, mode, cleanup)
        finally:
            if app == 'word':
                close_word_panel(d,w,case)
    return result


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument('version',choices=DRIVERS)
    parser.add_argument('app',choices=['native','word','chrome','electron'])
    parser.add_argument('mode',choices=['choose','system','idle'])
    parser.add_argument('cases',nargs='+')
    a = parser.parse_args()
    with display(True) as screen:
        os.environ['CUA_LAB_CONTEXT_DISPLAY'] = f"{screen['id']}:{screen['serial']}"
        with Driver(a.version) as d:
            for case in a.cases:
                result = observe(d,screen,a.app,case,a.mode)
                report(app=a.app,case=case,mode=a.mode,version=a.version,**result)
                time.sleep(.45)
                if result.get('moved') or result.get('front') is False:
                    break


if __name__ == '__main__':
    main()
