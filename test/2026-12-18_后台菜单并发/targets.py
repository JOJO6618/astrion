"""Isolated macOS fixtures. Word must be a distinct instance holding only the lab RTF."""
from contextlib import contextmanager
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / '2026-12-17_Cua后台右键'))
from lab import (Channel, Driver, DRIVERS, LAB, NATIVE, ROOT, Row, ask, check, current,
                 display, fixture, inside, inventory, report)
from word import fresh, placed, probe

OUT = ROOT / '_experiments/cu-menu-matrix'
DRIVERS.update(early=LAB/'cua-driver-early', fast=OUT/'cua-fast', wide=OUT/'cua-wide')
APPS = {'chrome': 'com.google.Chrome', 'electron': 'com.github.Electron'}


def system_click(panel: Row, op: str) -> int:
    return subprocess.run([OUT/'SystemClick', str(panel['pid']), str(panel['window']), op], timeout=4).returncode


def own_word() -> Row:
    rows = [w for w in inventory()['windows'] if w['title'].startswith('MenuLab417') and w['onScreen']]
    check(len(rows) == 1, 'no_unique_lab_document')
    w = fresh(rows[0])
    status = probe(w)
    check(status['windows'] == 1 and not status['menuWindows'] and not status['active'], 'unsafe_word')
    return w


def owned_window(w: Row) -> Row:
    live = current(w['pid'], w['id'], w['bundle'], w['instance'])
    check(live['bounds'] == w['bounds'], 'target_moved')
    if w['bundle'] == 'com.microsoft.Word':
        check(probe(w)['windows'] == 1 and live['title'] == w['title'], 'unexpected_document')
    else:
        check(live['title'].startswith('Matrix417'), 'unexpected_title')
    return live


@contextmanager
def web_app(d: Driver, s: Row, name: str):
    bundle = APPS[name]
    before = inventory()
    prior, = [a for a in before['apps'] if a['front'] and a['bundle'] in ('com.astrion.desktop','com.astrion.computeruse')]
    ids = {a['pid'] for a in before['apps'] if a['bundle'] == bundle}
    profile = tempfile.mkdtemp(dir=OUT, prefix=name + '-')
    child = None
    if name == 'chrome':
        app = '/Applications/Google Chrome.app'
        options = ['--user-data-dir='+profile, '--no-first-run', '--no-default-browser-check',
                   '--disable-features=Translate',
                   '--disable-background-networking', '--disable-sync', '--disable-extensions',
                   '--force-renderer-accessibility', '--disable-component-update',
                   '--app='+(HERE/'web/index.html').as_uri()]
        subprocess.run(['/usr/bin/open', '-n', '-g', '-a', app, '--args', *options], check=True, timeout=9)
    else:
        app = ROOT/'desktop-electron/node_modules/electron/dist/Electron.app/Contents/MacOS/Electron'
        env = os.environ.copy()
        env.pop('ELECTRON_RUN_AS_NODE', None)
        child = subprocess.Popen([app, HERE/'web/electron.cjs', profile, '--user-data-dir='+profile,
                                  '--force-renderer-accessibility'], env=env)
    w = None
    for _ in range(40):
        time.sleep(0.22)
        inv = inventory()
        apps = {a['pid']: a for a in inv['apps'] if a['pid'] not in ids and a['bundle'] == bundle}
        wins = [v for v in inv['windows'] if v['pid'] in apps and v['onScreen']
                and v['title'].startswith('Matrix417 Web Ready417')]
        if len(wins) == 1 and (not child or wins[0]['pid'] == child.pid):
            argv = subprocess.check_output(['/bin/ps', '-p', str(wins[0]['pid']), '-o', 'command='], text=True)
            check(profile in argv, 'profile_mismatch')
            w = dict(wins[0], instance=apps[wins[0]['pid']]['instance'], bundle=bundle)
            break
    if w is None and child and child.poll() is None:
        child.terminate()
        child.wait(timeout=5)
    check(w is not None, 'isolated_web_window_not_found')
    try:
        time.sleep(0.6)
        if any(a['instance'] == w['instance'] and a['front'] for a in inventory()['apps']):
            subprocess.run([OUT/'ReturnFocus',str(prior['pid']),str(w['pid']),str(w['id'])], check=True, timeout=4)
            time.sleep(0.42)
        owned_window(w)
        d.call('set_window_frame', dict(pid=w['pid'], window_id=w['id'], x=s['work']['x']+130,
                                       y=s['work']['y']+80, width=860, height=680))
        time.sleep(0.42)
        w = current(w['pid'],w['id'],bundle,w['instance'])
        check(inside(s, w), 'not_on_lab_display')
        yield w, None
    finally:
        if child and child.poll() is None:
            child.terminate()
            child.wait(timeout=5)
        time.sleep(0.28)
        inv = inventory()
        app = next((a for a in inv['apps'] if a['pid'] == w['pid'] and a['instance'] == w['instance']), None)
        if app:
            visible = [v for v in inv['windows'] if v['pid'] == w['pid'] and v['onScreen']]
            check(any(v['id'] == w['id'] and v['title'].startswith('Matrix417 Web') for v in visible)
                  and all(v['id'] == w['id'] or v['title'] == '翻译此页？' for v in visible), 'extra_web_window')
            req = dict(op='quit_app', pid=w['pid'], instance=w['instance'], allowed=[v['id'] for v in visible])
            resp = json.loads(subprocess.check_output([NATIVE/'host'], input=(json.dumps(req)+'\n').encode(), timeout=6))
            check(resp.get('requested'), 'close_refused')
            for _ in range(15):
                time.sleep(0.17)
                if not any(a['instance'] == w['instance'] for a in inventory()['apps']):
                    break
            else:
                raise RuntimeError('fixture_quit_unverified')


@contextmanager
def target(d: Driver, s: Row, name: str, case: str):
    if name == 'native':
        with Channel([str(OUT/'Matrix.app/Contents/MacOS/Matrix'), str(s['id']), case]) as peer:
            first = peer.receive()
            w = current(peer.proc.pid, first['id'], 'org.astrion.test.MenuLab')
            check(peer.proc.pid == first['pid'] and inside(s,w) and w['title'] == 'Matrix417 Native', 'wrong_fixture')
            try:
                yield w, peer
            finally:
                if peer.proc.poll() is None:
                    peer.send('quit')
    elif name == 'word':
        with placed(d, s, own_word()) as w:
            yield w, None
    else:
        with web_app(d, s, name) as result:
            yield result
