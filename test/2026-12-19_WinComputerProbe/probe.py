"""Windows-only probe. Uses only the HWNDs supplied by the synthetic child."""
import base64
import ctypes as c
from ctypes import wintypes as w
import io
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess as sp
import tempfile
import time

import win32gui as gui
import win32process
from PIL import Image

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
DESKTOP = next(p / 'desktop-electron' for p in (ROOT, *ROOT.parents) if (p / 'desktop-electron/.cache/astrion-windows-helper.exe').exists())
HELPER = DESKTOP / '.cache/astrion-windows-helper.exe'
USER = c.windll.user32
USER.SetProcessDpiAwarenessContext(c.c_void_p(-4))
DWM = c.windll.dwmapi
RESULT = {'os': platform.platform(), 'helper': 'desktop-electron/.cache/astrion-windows-helper.exe'}


def compile_fixture(out: Path) -> None:
    d = Path(os.environ['WINDIR']) / 'Microsoft.NET/Framework64/v4.0.30319'
    refs = ['/r:' + str(d/'WPF'/(k+'.dll')) for k in ('WindowsBase','UIAutomationClient','UIAutomationTypes')]
    sp.run([d/'csc.exe','/nologo','/codepage:65001','/out:'+str(out),*refs,HERE/'Fixture.cs'],check=True)


def uia(exe: Path, hwnd: int, pid: int, mode: str) -> list[str]:
    r = sp.run([exe,'uia',str(hwnd),str(pid),mode],capture_output=True,timeout=8)
    return r.stdout.decode('ascii','replace').splitlines() + (['error '+str(r.returncode)] if r.returncode else [])


def rect(hwnd: int) -> list[int]:
    b = w.RECT()
    if DWM.DwmGetWindowAttribute(w.HWND(hwnd),9,c.byref(b),c.sizeof(b)):
        raise RuntimeError('DWM bounds unavailable')
    return [b.left,b.top,b.right,b.bottom]


def capture(*args: object) -> tuple[dict, Image.Image | None]:
    t = time.perf_counter()
    r = sp.run([HELPER,*map(str,args)],capture_output=True,timeout=8)
    out = {'ms': round((time.perf_counter()-t)*1000,1)}
    if r.returncode:
        out['error'] = r.stderr.decode('utf-8','replace').strip()[:150]
        return out,None
    image = Image.open(io.BytesIO(r.stdout)).convert('RGB')
    out.update(size=image.size, rgb=image.getpixel((image.width//2, image.height*4//5)))
    return out,image


class Mouse(c.Structure):
    _fields_ = [('x',w.LONG),('y',w.LONG),('data',w.DWORD),('flags',w.DWORD),('time',w.DWORD),('extra',c.c_size_t)]


class Key(c.Structure):
    _fields_ = [('vk',w.WORD),('scan',w.WORD),('flags',w.DWORD),('time',w.DWORD),('extra',c.c_size_t)]


class Payload(c.Union):
    _fields_ = [('mouse',Mouse),('key',Key)]


class Input(c.Structure):
    _fields_ = [('kind',w.DWORD),('payload',Payload)]


def send(*actions: Mouse | Key) -> None:
    a = (Input*len(actions))(*(Input(0,Payload(mouse=i)) if isinstance(i,Mouse) else Input(1,Payload(key=i)) for i in actions))
    if USER.SendInput(len(a),a,c.sizeof(Input)) != len(a):
        raise RuntimeError('SendInput incomplete')


def owner(hwnd: int) -> int:
    return win32process.GetWindowThreadProcessId(hwnd)[1] if gui.IsWindow(hwnd) else 0


def inputs(h: int, pid: int, edit: int, button: int, ask, state) -> None:
    old = gui.GetCursorPos()
    last = None
    def ready() -> bool:
        return (gui.GetForegroundWindow()==h and owner(h)==pid and not gui.IsIconic(h)
                and not any(USER.GetAsyncKeyState(i)&32768 for i in (1,2,16,17,18,91,92)))
    def check() -> None:
        if not ready():
            raise RuntimeError('cancelled: focus or input changed')
    def point(x: int,y: int, child: int) -> None:
        nonlocal last
        check()
        if gui.WindowFromPoint((x,y))!=child or owner(child)!=pid:
            raise RuntimeError('cancelled: hit test')
        origin_x,origin_y,width,height=[USER.GetSystemMetrics(i) for i in (76,77,78,79)]
        send(Mouse(int((x-origin_x+0.5)*65536/width),int((y-origin_y+0.5)*65536/height),0,0xc001))
        start=time.perf_counter()
        while time.perf_counter()-start < .65 and gui.GetCursorPos()!=(x,y):
            check()
            time.sleep(.01)
        actual=gui.GetCursorPos()
        RESULT.setdefault('movement',[]).append([round((time.perf_counter()-start)*1000),actual[0]-x,actual[1]-y])
        check()
        if actual!=(x,y) or gui.WindowFromPoint(actual)!=child:
            raise RuntimeError('cancelled: cursor changed')
        last=actual
    ask('target')
    time.sleep(.12)
    check()
    try:
        focus = win32process.GetWindowThreadProcessId(h)[0]
        def check_edit() -> None:
            check()
            info = (c.c_ubyte*72)()
            c.c_uint.from_buffer(info).value=72
            if not USER.GetGUIThreadInfo(focus,c.byref(info)) or c.c_void_p.from_buffer(info,16).value!=edit:
                raise RuntimeError('cancelled: edit lost focus')
        check_edit()
        send(Key(17),Key(65),Key(65,0,2),Key(17,0,2))
        start=time.perf_counter()
        while not state()[5] and time.perf_counter()-start<.8:
            check_edit()
            time.sleep(.015)
        RESULT['ctrl_a_ms']=round((time.perf_counter()-start)*1000)
        RESULT['ctrl_a_selected']=state()[5]
        text='电脑操作 Win 🧪'
        encoded=text.encode('utf-16-le')
        check_edit()
        send(*(Key(0,int.from_bytes(encoded[i:i+2],'little'),flag) for i in range(0,len(encoded),2) for flag in (4,6)))
        start=time.perf_counter()
        while state()[6]!=text and time.perf_counter()-start<.8:
            check_edit()
            time.sleep(.015)
        RESULT['type_ms']=round((time.perf_counter()-start)*1000)
        RESULT['unicode_exact']=state()[6]==text
        RESULT['text_len']=len(state()[6])
        left,top,right,bottom=gui.GetWindowRect(button)
        before=state()[0]
        point((left+right)//2,(top+bottom)//2,button)
        send(Mouse(flags=2),Mouse(flags=4))
        time.sleep(.1)
        RESULT['click_delta']=state()[0]-before
        x,y=gui.ClientToScreen(h,(100,250))
        point(x,y,h)
        send(Mouse(data=120,flags=0x800))
        time.sleep(.08)
        RESULT['wheel']=state()[1]
        check()
        try:
            send(Mouse(flags=2))
            for step in range(1,13):
                if gui.GetForegroundWindow()!=h or owner(h)!=pid or gui.GetCursorPos()!=last:
                    raise RuntimeError('cancelled drag')
                last=(x+step*10,y)
                USER.SetCursorPos(*last)
                time.sleep(.016)
        finally:
            send(Mouse(flags=4))
        time.sleep(.08)
        RESULT['drag_dx']=state()[2]
        point(x,y,h)
        send(Mouse(flags=8),Mouse(flags=16))
        time.sleep(.2)
        popups=[]
        gui.EnumWindows(lambda win,_: popups.append(win) if owner(win)==pid and gui.IsWindowVisible(win) and gui.GetClassName(win)=='#32768' else None,None)
        RESULT['menu_hwnds']=len(popups)
        if len(popups)==1 and gui.GetForegroundWindow()==h and owner(popups[0])==pid:
            check()
            send(Key(40),Key(40,0,2),Key(13),Key(13,0,2))
            time.sleep(.15)
        RESULT['menu_open_and_chosen']=state()[3:5]
        ask('side')
        time.sleep(.06)
        RESULT['focus_change_blocked']=not ready() and owner(gui.GetForegroundWindow())==pid
    finally:
        if gui.GetCursorPos()==last:
            USER.SetCursorPos(*old)


def run(exe: Path) -> None:
    with sp.Popen([exe],stdin=sp.PIPE,stdout=sp.PIPE,text=True,creationflags=sp.CREATE_NO_WINDOW) as p:
        def ask(op: str) -> str:
            print(op,file=p.stdin,flush=True)
            reply=p.stdout.readline().strip()
            if not reply:
                raise RuntimeError('fixture stopped')
            return reply
        def state() -> list:
            row=ask('state').split(' ')
            return [*map(int,row[:6]),base64.b64decode(row[6]).decode('utf-16-le')]
        try:
            h,cover,edit,button,dpi,screens,remote=map(int,p.stdout.readline().split())
            if not all(owner(k)==p.pid for k in (h,cover,edit,button)):
                raise RuntimeError('identity')
            wid=f'{h}:{p.pid}'
            RESULT.update(dpi=dpi,screens=screens,remote_session=bool(remote),same_title=gui.GetWindowText(h)==gui.GetWindowText(cover) and h!=cover)
            RESULT['window_rect']=gui.GetWindowRect(h)
            RESULT['dwm_bounds']=rect(h)
            RESULT['button_rect']=gui.GetWindowRect(button)
            ask('cover')
            time.sleep(.24)
            RESULT['uia']=uia(exe,h,p.pid,'write')
            time.sleep(.15)
            RESULT['uia_independent']={'count':state()[0],'text':state()[6]=='UIA-中文','behind':gui.GetForegroundWindow()==cover,'target_active':gui.GetForegroundWindow()==h}
            if os.environ.get('INPUT_ONLY'):
                ask('side')
                try:
                    inputs(h,p.pid,edit,button,ask,state)
                except RuntimeError as error:
                    RESULT['input_error']=str(error)
                return
            ask('cover')
            time.sleep(.14)
            x,y=gui.ClientToScreen(h,(250,250))
            if gui.WindowFromPoint((x,y))==cover and gui.GetForegroundWindow()==cover:
                RESULT['covered'],image=capture('window',wid)
                if image:
                    image.save(HERE/'synthetic.png')
                # Region helper crops the monitor in memory; only inspect one RGB sample.
                def sample():
                    if gui.WindowFromPoint((x,y))!=cover or owner(cover)!=p.pid:
                        return 'occlusion changed'
                    return capture('region',x,y,x-5,y-5,10,10)[0]
                RESULT['overlay_before']=sample()
                RESULT['affinity_ok']=ask('exclude')
                time.sleep(.12)
                RESULT['overlay_after']=sample()
                RESULT['excluded_window']=capture('window',f'{cover}:{p.pid}')[0]
                ask('include')
            ask('side')
            ask('target')
            time.sleep(.15)
            timings=[capture('window',wid)[0] for _ in range(6)]
            RESULT['samples']=timings
            RESULT['median_ms']=statistics.median(v['ms'] for v in timings)
            try:
                inputs(h,p.pid,edit,button,ask,state)
            except RuntimeError as error:
                RESULT['input_error']=str(error)
            ask('move')
            time.sleep(.16)
            RESULT['moved_bounds']=rect(h)
            RESULT['resized']=capture('window',wid)[0]
            ask('min')
            time.sleep(.35)
            RESULT['iconic']=bool(gui.IsIconic(h))
            RESULT['min_uia']=uia(exe,h,p.pid,'read')
            RESULT['min_capture']=capture('window',wid)[0]
            ask('restore')
            time.sleep(.28)
            RESULT['restored']=capture('window',wid)[0]
            ask('closeCover')
            if not gui.IsWindow(cover):
                RESULT['stale']=capture('window',f'{cover}:{p.pid}')[0]
            RESULT['pid_mismatch']=capture('window',f'{h}:{os.getpid()}')[0]
        finally:
            if p.poll() is None:
                p.terminate()
            p.wait(timeout=3)


if __name__=='__main__':
    with tempfile.TemporaryDirectory() as tmp:
        fixture=Path(tmp)/'Fixture.exe'
        compile_fixture(fixture)
        run(fixture)
    report=json.dumps(RESULT,indent=2)
    name='inputs.json' if os.environ.get('INPUT_ONLY') else 'native-retest.json'
    (HERE/name).write_text(report+'\n',encoding='utf-8')
    print(report)
