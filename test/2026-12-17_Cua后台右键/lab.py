"""Local macOS test tools. Never persist a screenshot, AX value or document title."""
from __future__ import annotations

import hashlib
import json
from contextlib import contextmanager
from pathlib import Path
import secrets
import subprocess
import sys
import time
from typing import Any, Iterator

ROOT = Path(__file__).resolve().parents[2]
LAB = ROOT / '_experiments/cu-menu-lab'
NATIVE = ROOT / 'desktop-electron/.cache/computer-use'
APP = LAB / 'MenuLab.app/Contents/MacOS/MenuLab'
sys.path.insert(0, str(ROOT / 'test/2026-12-16_ComputerUse驱动对测'))
from transport import Channel, MCP, CUA  # noqa: E402

Row = dict[str, Any]
DRIVERS = {'official': CUA, 'base': LAB / 'cua-driver-base',
           'experiment': LAB / 'cua-driver-experiment'}


def check(ok: bool, why: str) -> None:
    if not ok:
        raise RuntimeError(why)


def report(**row: Any) -> None:
    print(json.dumps(row, ensure_ascii=False, separators=(',', ':')), flush=True)


def inventory() -> Row:
    return json.loads(subprocess.check_output([NATIVE / 'host'], timeout=5,
                                              input=b'{"op":"inventory"}\n'))


def current(pid: int, wid: int, bundle: str, instance: str | None = None) -> Row:
    info = inventory()
    app = next((a for a in info['apps'] if a['pid'] == pid and a['bundle'] == bundle), None)
    check(app is not None and app['known'] and not app['front'] and not app['hidden']
          and (instance is None or app['instance'] == instance), 'app_changed')
    win = next((w for w in info['windows'] if w['pid'] == pid and w['id'] == wid), None)
    check(win is not None and win['onScreen'], 'window_changed')
    return {**win, 'instance': app['instance'], 'bundle': bundle}


def inside(s: Row, w: Row) -> bool:
    return all(s['bounds'][axis] <= w['bounds'][axis] and
               w['bounds'][axis] + w['bounds'][size] <= s['bounds'][axis] + s['bounds'][size]
               for axis, size in [('x', 'width'), ('y', 'height')])


def ask(ch: Channel, cmd: str = 'status') -> Row:
    ch.send(cmd)
    result = ch.receive(4)
    check('error' not in result, result.get('error', 'failed'))
    return result


def screen_map() -> dict[int, Row]:
    return {s['id']: s for s in inventory()['screens']}


@contextmanager
def display(virtual: bool) -> Iterator[Row]:
    original = screen_map()
    main = next(s for s in original.values() if s['primary'])
    if not virtual:
        yield main
        return
    serial = secrets.randbelow(2**30) + 1
    with Channel([str(NATIVE / 'display'), '1920', '1080', '2', str(serial), 'AstrionMenuLab']) as proc:
        did = proc.receive()['id']
        for _ in range(20):
            screens = screen_map()
            if did in screens and screens[did]['pixel_width'] == 3840:
                break
            time.sleep(0.1)
        s = screens[did]
        check(did not in original and s['uuid'] and not s['primary'] and not s['builtin']
              and screens[main['id']]['primary'] and s['serial'] == serial and s['vendor'] == 0x4153
              and s['scale'] == 2 and s['bounds']['width'] == 1920 and s['bounds']['height'] == 1080
              and s['pixel_width'] == 3840 and s['pixel_height'] == 2160, 'unexpected_display')
        report(display='virtual', id=did, bounds=s['bounds'], scale=s['scale'])
        yield s
    for _ in range(25):
        screens = screen_map()
        if set(screens) == set(original) and screens[main['id']]['primary']:
            break
        time.sleep(0.1)
    check(set(screens) == set(original) and screens[main['id']]['primary'], 'display_not_restored')
    report(display_released=True)


@contextmanager
def fixture(mode: str, screen: int = 0) -> Iterator[tuple[Channel, Row]]:
    with Channel([str(APP), mode, str(screen)]) as peer:
        row = peer.receive()
        check(row.get('pid') == peer.proc.pid and row.get('window', 0) > 0 and
              (not screen or screen == row['screen']), 'fixture_identity')
        try:
            yield peer, row
        finally:
            if peer.proc.poll() is None:
                peer.send('quit')


@contextmanager
def control(w: Row) -> Iterator[tuple[Channel, Channel]]:
    with fixture('sentinel') as (front, c):
        ask(front, 'ownFront')
        time.sleep(0.24)
        status = ask(front, 'reset')
        check(status['front'] and status['key'], 'no_control_focus')
        with Channel([str(LAB / 'FrontProbe'), str(c['pid']), str(c['window']),
                      str(w['pid']), str(w['id'])]) as probe:
            check('error' not in probe.receive(), 'control_identity')
            check(ask(probe, 'pulse')['events'] == 1, 'pulse_not_sent')
            time.sleep(0.1)
            check(ask(front)['pulse'] == 1, 'uncalibrated_control')
            yield front, probe


class Driver(MCP):
    def __init__(self, name: str) -> None:
        self.kind, self.seq = 'cua', 0
        path = DRIVERS[name]
        sha = hashlib.sha256(path.read_bytes()).hexdigest()
        if name == 'official':
            check(sha == '7267c9a5bf2c5698dc9cbc30c1941e6e2b7272b175834c52c2b08ee4fe97021c', 'wrong_binary')
        Channel.__init__(self, [str(path), 'mcp', '--direct', '--embedded'])
        try:
            self.discover()
            check(self.version['version'] == '0.76.3', 'wrong_version')
            report(driver=name, sha256=sha)
        except BaseException:
            self.close()
            raise

    def tree(self, w: Row, image: bool = False) -> Row:
        raw = self.call('get_window_state', dict(pid=w['pid'], window_id=w['id'],
                        include_screenshot=image, screenshot_format='png', verbose=True,
                        include_accessibility_tree=True, tree_format='elements', max_elements=1600))
        p = raw.get('structuredContent', {})
        check(p.get('pid') == w['pid'] and p.get('window_id') == w['id'], 'wrong_tree')
        return p

    def right(self, w: Row, tree: Row, area: Row, route: str, point: tuple[float, float]) -> Row:
        args = dict(delivery_mode='background', button='right', post_action_wait='none')
        check(area['role'] == 'AXTextArea' and 'AXShowMenu' in area.get('actions', []), 'not_text')
        if route == 'ax':
            args.update(element_token=area['element_token'])
        else:
            b, f = w['bounds'], area['frame']
            x, y = point
            check(f['x'] < x < f['x'] + f['w'] and f['y'] < y < f['y'] + f['h']
                  and b['x'] < x < b['x'] + b['width'] and b['y'] < y < b['y'] + b['height']
                  and tree['screenshot_frame_valid'], 'point_not_confirmed')
            args.update(pid=w['pid'], window_id=w['id'],
                        x=int((x-b['x'])*tree['screenshot_width']/b['width']),
                        y=int((y-b['y'])*tree['screenshot_height']/b['height']))
        live = current(w['pid'], w['id'], w['bundle'], w['instance'])
        check(live['bounds'] == w['bounds'] and live['title'] == w['title'], 'window_moved')
        start = time.monotonic()
        raw = self.call('click', args)
        p = raw.get('structuredContent', {})
        return dict(error=bool(raw.get('isError')), ms=round((time.monotonic()-start)*1000),
                    **{k: p.get(k) for k in ['code', 'reason', 'effect', 'route', 'user_disturbance']})


def metrics(front: Channel, probe: Channel) -> Row:
    z, f = ask(probe), ask(front)
    return dict(sent=z['events'], received=f['pulse'], key=f['key'], front=f['front'],
                lost=f['losses'], deactivated=f['deactivations'], switches=f['frontChanges'],
                moved=f['pointerMoved'], samples=f['samples'], order_samples=z['samples'],
                above=z['above'], overlap=z['overlap'], missing=z['missing'], menu_frames=z['menuFrames'])
