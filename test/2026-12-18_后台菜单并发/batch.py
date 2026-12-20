"""Capture one short, serial, guarded run with a new log and no user content."""
import argparse
from contextlib import redirect_stdout
import ctypes
import json
import os
import re
import sys
import time

from actions import NATIVE, WEB, WORD
from sample import trial
from suite import observe
from targets import DRIVERS, OUT, Driver, Row, check, display, inventory, report, target

DRIVERS.update(final=OUT / 'cua-final', probe=OUT / 'cua-probe')


def ready() -> None:
    front = [a['bundle'] for a in inventory()['apps'] if a['front']]
    check(front in (['com.astrion.desktop'], ['com.astrion.computeruse']), 'operator_busy')
    cg = ctypes.CDLL('/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics')
    elapsed = cg.CGEventSourceSecondsSinceLastEventType
    elapsed.restype = ctypes.c_double
    elapsed.argtypes = [ctypes.c_int32, ctypes.c_uint32]
    # HID state, event age only. The sentinel and SystemClick check again before delivery.
    check(all(elapsed(1, k) > 2 for k in (1, 3, 5, 10, 22, 25)), 'operator_busy')


def emit(a: argparse.Namespace, case: str, result: Row) -> bool:
    report(app=a.app, case=case, mode=a.mode, version=a.version, **result)
    keys = ('code', 'excluded', 'us', 'layers', 'remaining', 'during', 'post', 'choice', 'end')
    print(case, *(result.get(k) for k in keys), file=sys.stderr, flush=True)
    # SystemClick also resets the HID idle clock. Keep the next preflight strict.
    time.sleep(2.25 if a.mode == 'system' else .7)
    return not (result.get('moved') or result.get('front') is False or result.get('switches')
                or result.get('code') == 'user_busy' or result.get('key_after') is False)


def run(a: argparse.Namespace) -> None:
    ready()
    os.environ.pop('CUA_LAB_CONTROL', None)
    if a.control:
        os.environ['CUA_LAB_CONTROL'] = '1'
    report(control=a.control, physical=a.physical, click_ms=40)
    with display(not a.physical) as screen:
        os.environ.pop('CUA_LAB_CONTEXT_DISPLAY', None)
        if not screen['primary']:
            os.environ['CUA_LAB_CONTEXT_DISPLAY'] = f"{screen['id']}:{screen['serial']}"
        with Driver(a.version) as driver:
            if a.app in ('chrome', 'electron'):
                with target(driver, screen, a.app, 'web') as (w, peer):
                    for case in a.cases:
                        ready()
                        result = trial(driver, w, peer, a.app, case, a.mode)
                        if not emit(a, case, result) or result.get('end', {}).get('page') == 'Open417':
                            break
            else:
                for case in a.cases:
                    ready()
                    if not emit(a, case, observe(driver, screen, a.app, case, a.mode)):
                        break
    report(finished=True)


def main() -> None:
    p = argparse.ArgumentParser()
    p.add_argument('series')
    p.add_argument('version', choices=['official', 'base', 'fast', 'wide', 'final', 'probe'])
    p.add_argument('app', choices=['native', 'word', 'chrome', 'electron'])
    p.add_argument('mode', choices=['idle', 'choose', 'system'])
    p.add_argument('cases', nargs='+')
    p.add_argument('--control', action='store_true')
    p.add_argument('--physical', action='store_true')
    a = p.parse_args()
    check(bool(re.fullmatch(r'[a-z0-9-]+', a.series)), 'invalid_series')
    diagnostic = a.version in ('wide', 'probe')
    check(not a.control or diagnostic, 'fixture_control_only')
    check(not diagnostic or a.app == 'native', 'fixture_driver_only')
    check(not a.physical or (a.app == 'native' and a.mode == 'idle'), 'physical_fixture_only')
    for case in a.cases:
        name, method = case.split('.')
        check(name in dict(native=NATIVE, word=WORD).get(a.app, WEB), 'invalid_target')
        if a.app == 'word':
            check(case in ('font.arrow', 'size.arrow', 'case.ax', 'quick.ax', 'format.ax')
                  or method == 'show', 'word_observation_only')
    with (OUT / (a.series + '.jsonl')).open('x', encoding='utf-8') as stream, redirect_stdout(stream):
        try:
            run(a)
        except Exception as exc:
            reason = str(exc) if re.fullmatch(r'[a-zA-Z0-9_]+', str(exc)) else type(exc).__name__
            report(stopped=reason)
            raise


if __name__ == '__main__':
    main()
