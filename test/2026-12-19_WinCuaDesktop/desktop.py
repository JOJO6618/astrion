"""Interactive Windows lab. No screenshots, system titles or user text in output."""
import base64
import ctypes as ct
from io import BytesIO
import json
from pathlib import Path
import subprocess as sp
import tempfile
import time

import psutil
import win32api as api
import win32gui as gui
import win32process as wp
from PIL import Image
from client import DesktopClient, HERE, SHA
from desktop_state import state

user = ct.windll.user32
user.SetProcessDpiAwarenessContext(ct.c_void_p(-4))
SIZE = (api.GetSystemMetrics(0), api.GetSystemMetrics(1))
POINT = (600, 400)
BLUE, RED = (25, 69, 111), (221, 51, 68)


def require(ok: bool, reason: str) -> None:
    if not ok:
        raise RuntimeError(reason)


def sync() -> None:
    for _ in range(3):
        ct.windll.dwmapi.DwmFlush()


def owner(hwnd: int) -> int:
    return wp.GetWindowThreadProcessId(hwnd)[1]


class Lab:
    def __init__(self, proc: sp.Popen, client: DesktopClient, cursor: tuple):
        self.proc, self.client, self.cursor = proc, client, cursor
        self.identity = psutil.Process(proc.pid)
        self.main, self.cover, self.a, self.b, self.edit = map(int, proc.stdout.readline().split())
        self.front = self.main
        self.frames, self.actions = {}, {}
        sync()

    def command(self, op: str) -> str:
        self.proc.stdin.write(op + '\n')
        self.proc.stdin.flush()
        value = self.proc.stdout.readline().strip()
        require(bool(value), 'fixture closed')
        if op != 'state':
            sync()
        return value

    def check(self) -> None:
        require(state() == 'unlocked' and self.identity.is_running(), 'session or fixture changed')
        require(gui.GetForegroundWindow() == self.front and owner(self.front) == self.proc.pid, 'focus changed')
        require(gui.GetCursorPos() == self.cursor, 'pointer changed')
        require(not any(api.GetAsyncKeyState(v) & 0x8000 for v in (1, 2, 4, 16, 17, 18, 27, 91, 92)), 'user input')
        require(gui.GetWindowRect(self.main) == (0, 0, *SIZE) and gui.IsWindowVisible(self.main), 'geometry')
        h = gui.GetTopWindow(0)
        while h and h != self.main:
            if gui.IsWindowVisible(h) and h != self.cover:
                l, t, r, b = gui.GetWindowRect(h)
                cloaked = ct.c_uint()
                invisible = (ct.windll.dwmapi.DwmGetWindowAttribute(ct.c_void_p(h), 14, ct.byref(cloaked), 4) == 0
                             and cloaked.value != 0)
                require(invisible or min(r, SIZE[0]) <= max(l, 0) or min(b, SIZE[1]) <= max(t, 0), 'foreign surface')
            h = gui.GetWindow(h, 2)
        require(h == self.main, 'missing lab window')
        for xy in (POINT, (300, 200), (700, 460), (350, 230), (820, 460), (410, 230)):
            require(owner(gui.WindowFromPoint(xy)) == self.proc.pid, 'foreign hit')

    def snapshot(self, label: str, small=False, window=False):
        self.check()
        args = dict(max_image_dimension=SIZE[0] // 2) if small else {}
        if window:
            args.update(pid=self.proc.pid, window_id=self.main, include_screenshot=True,
                        include_accessibility_tree=True, tree_format='elements', max_elements=30)
        start = time.perf_counter()
        result = self.client.request('get_window_state' if window else 'get_desktop_state', **args)
        ms = round((time.perf_counter() - start) * 1000, 1)
        data = result.get('structuredContent') or {}
        require(not result.get('isError'), 'capture refused ' + str(data.get('code')))
        self.check()
        png = base64.b64decode(next(row['data'] for row in result['content'] if row['type'] == 'image'))
        im = Image.open(BytesIO(png)).convert('RGB')
        w, h = im.size
        corners = all(im.getpixel((x, y)) == BLUE for x in (12, w-13) for y in (12, h-13))
        require(corners, 'fixture corner mismatch')
        color = im.getpixel((700*w//SIZE[0], 460*h//SIZE[1]))
        ref = data.get('capture_id')
        row = dict(size=[w,h], ms=ms, bytes=len(png), capture_ref=bool(ref), corners=corners,
                   sample={BLUE:'base', RED:'cover', (0,0,0):'black'}.get(color, 'other'))
        if window:
            row['elements'] = len(data.get('elements', []))
        else:
            require((data['screen_width'], data['screen_height']) == SIZE and
                    (w,h) == (data['screenshot_width'], data['screenshot_height']), 'size mismatch')
            row['overlay'] = data.get('agent_overlay_capture')
            row['dpi_scale'] = data.get('scale_factor')
        if label == 'covered':
            im.paste((80,80,80), (498,338,742,502))
            row['masked_no_red'] = RED not in im.getdata()
        self.frames[label] = row
        print(label, row, flush=True)
        return ref

    def action(self, label: str, name='click', ref=None, small=False, background=False, target=False, **args):
        if name == 'click':
            args.update(x=300 if small else 600, y=200 if small else 400)
            if ref:
                args['capture_id'] = ref
        if target:
            args['target'] = dict(kind='desktop', display_id='primary')
        else:
            args['scope'] = 'desktop'
        args['delivery_mode'] = 'background' if background else 'foreground'
        before = list(map(int, self.command('state').split()))
        self.check()
        require(gui.WindowFromPoint(POINT) == (self.a if self.front == self.main else self.b), 'wrong button')
        if name == 'press_key':
            require(before[9] == 1 and self.front == self.main, 'editor not focused')
        result = self.client.request(name, **args)
        sync()
        data = result.get('structuredContent') or {}
        after = list(map(int, self.command('state').split()))
        cursor = gui.GetCursorPos()
        row = dict(error=bool(result.get('isError')), code=data.get('code'), unchanged_pointer=cursor == self.cursor,
                   delta=[after[i]-before[i] for i in (0,1,2,3,8)])
        if after[8] != before[8]:
            row['down_xy_dx'] = after[4:7]
        if before[2:4] != after[2:4]:
            row['wheel_x'] = after[7]
        if name == 'press_key':
            row['editor_equals_7'] = bool(after[10])
        self.actions[label] = row
        print(label, row, flush=True)
        if cursor != self.cursor:
            known = [POINT, (300,200), (700,460), (350,230), (820,460), (410,230)]
            require(any(abs(x-cursor[0])+abs(y-cursor[1]) <= 3 for x,y in known), 'external pointer change')
            self.cursor = cursor
        self.check()

    def run(self) -> dict:
        first = self.snapshot('cold')
        require(first and SIZE[0] >= 1700 and SIZE[1] >= 1000, 'unsupported lab geometry or missing capture')
        for i in range(4):
            self.snapshot('warm' + str(i))
        self.action('old_after_refresh', ref=first)
        self.action('explicit_background', background=True)
        self.action('physical_no_ref', target=True)
        small = self.snapshot('half', small=True)
        require(small and self.frames['half']['size'] == [v//2 for v in SIZE], 'half reference missing')
        self.action('half_ref', ref=small, small=True)
        self.action('half_no_ref', small=True)
        win = self.snapshot('window', window=True)
        if win:
            self.action('window_ref_as_desktop', ref=win)
        self.action('desktop_ref_after_window', ref=small, small=True)
        self.snapshot('half_again', small=True)
        for scale in (2, 1):
            self.action('wheel_div' + str(scale), 'scroll', x=700//scale, y=460//scale, direction='up', amount=1)
            self.action('drag_div' + str(scale), 'drag', from_x=700//scale, from_y=460//scale,
                        to_x=820//scale, to_y=460//scale, duration_ms=180)
        self.command('focus')
        self.action('key', 'press_key', key='7')
        fresh = self.snapshot('before_cover')
        require(fresh and gui.WindowFromPoint(POINT) == self.a, 'invalid original')
        self.command('cover')
        self.front = self.cover
        self.check()
        blocked = gui.WindowFromPoint(POINT) != self.a
        require(blocked, 'cover missing')
        # Only in the fixture: compare the raw driver to the guard decision.
        self.action('old_after_cover', ref=fresh)
        self.action('covered_wheel', 'scroll', x=700, y=460, direction='up', amount=1)
        self.snapshot('covered')
        self.snapshot('window_under_cover', window=True)
        excluded = self.command('exclude') == 'True'
        self.snapshot('excluded')
        hit = gui.WindowFromPoint(POINT) == self.b
        restored = self.command('include') == 'True'
        self.snapshot('included')
        self.command('hide')
        self.front = self.main
        self.snapshot('after_hide')
        return dict(sha256=SHA, screen=SIZE, guard_would_block=blocked, exclude_ok=excluded,
                    excluded_still_hit=hit, include_ok=restored, frames=self.frames, actions=self.actions,
                    overlay_absent=not gui.FindWindow('Cua.AgentCursorOverlay', None))


def run(tmp: Path, experiment=Lab) -> dict:
    exe = tmp / 'DesktopFixture.exe'
    sp.run([r'C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe', '/nologo', '/codepage:65001',
            '/r:System.Windows.Forms.dll', '/r:System.Drawing.dll', '/out:' + str(exe), HERE/'DesktopFixture.cs'], check=True)
    with DesktopClient(tmp) as client:
        client.init()
        require(state() == 'unlocked', 'not unlocked')
        cursor, front = gui.GetCursorPos(), gui.GetForegroundWindow()
        proc = sp.Popen([exe], stdin=sp.PIPE, stdout=sp.PIPE, text=True, creationflags=sp.CREATE_NO_WINDOW)
        lab = None
        try:
            lab = experiment(proc, client, cursor)
            deadline = time.monotonic() + 1
            while time.monotonic() < deadline and gui.GetForegroundWindow() != lab.main:
                sync()
            active = gui.GetForegroundWindow()
            print('startup original,fixture,null,owned,cursor', active == front, active == lab.main,
                  not active, bool(active and owner(active) == proc.pid), gui.GetCursorPos() == cursor)
            if gui.GetForegroundWindow() != lab.main:
                require(gui.GetForegroundWindow() == front and gui.GetCursorPos() == cursor and
                        state() == 'unlocked' and lab.identity.is_running() and owner(lab.main) == proc.pid,
                        'desktop changed during setup')
                client.request('bring_to_front', pid=proc.pid, window_id=lab.main)
                sync()
            report = lab.run()
        finally:
            if lab and proc.poll() is None and gui.GetForegroundWindow() in (lab.main, lab.cover):
                if state() == 'unlocked' and gui.GetCursorPos() == lab.cursor:
                    api.SetCursorPos(cursor)
            proc.stdin.close()
            try:
                proc.wait(3)
            except sp.TimeoutExpired:
                proc.terminate()
                proc.wait(3)
        sync()
        report.update(pointer_restored=gui.GetCursorPos() == cursor, foreground_restored=gui.GetForegroundWindow() == front)
        return report


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        result = run(Path(tmp))
    (HERE/'desktop-results.json').write_text(json.dumps(result, indent=2) + '\n', encoding='utf8')
