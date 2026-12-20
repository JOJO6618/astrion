"""Compare observed input with API success only while our synthetic window owns focus."""
from probe import (HERE, USER, Key, Mouse, compile_fixture, gui, owner, send, c, sp,
                   time, json, tempfile, Path, win32process)
import base64


def desktop_name(desktop: int) -> str:
    buf = c.create_unicode_buffer(128)
    return buf.value if USER.GetUserObjectInformationW(desktop,2,buf,c.sizeof(buf),None) else 'unknown'


def diagnose(exe: Path) -> dict:
    p = sp.Popen([exe],stdin=sp.PIPE,stdout=sp.PIPE,text=True,creationflags=sp.CREATE_NO_WINDOW)
    result = {}
    def cmd(text: str) -> str:
        print(text,file=p.stdin,flush=True)
        return p.stdout.readline().strip()
    def active() -> bool:
        return gui.GetForegroundWindow()==h and owner(h)==p.pid and not any(USER.GetAsyncKeyState(k)&32768 for k in (1,2,16,17,18,91,92))
    def snapshot() -> list:
        row=cmd('state').split(' ')
        return [*map(int,row[:6]),len(base64.b64decode(row[6]))//2]
    def last_event() -> int:
        info = (c.c_uint32*2)(8,0)
        USER.GetLastInputInfo(c.byref(info))
        return info[1]
    old=gui.GetCursorPos()
    try:
        h,cover,edit,button,*_=map(int,p.stdout.readline().split())
        tid=win32process.GetWindowThreadProcessId(h)[0]
        desk=USER.OpenInputDesktop(0,False,1)
        result['desktops']=[desktop_name(USER.GetThreadDesktop(tid)),desktop_name(desk)]
        USER.CloseDesktop(desk)
        from probe import uia
        result['initial_activation']=active()
        result['uia']=uia(exe,h,p.pid,'write')
        cmd('target')
        time.sleep(.25)
        if not active():
            return dict(result,blocked='inactive')
        info = (c.c_ubyte*72)()
        c.c_uint.from_buffer(info).value=72
        if not USER.GetGUIThreadInfo(tid,c.byref(info)) or c.c_void_p.from_buffer(info,16).value!=edit:
            return {'blocked':'lost edit focus'}
        result['before']=snapshot()
        t=last_event()
        send(Key(0,0x4e2d,4),Key(0,0x4e2d,6))
        time.sleep(.25)
        result['unicode_last_event_changed']=t!=last_event()
        result['after']=snapshot()
        x,y=gui.ClientToScreen(h,(100,250))
        if not active() or gui.WindowFromPoint((x,y))!=h:
            return result
        t=last_event()
        send(Mouse(int((x+.5)*65536/USER.GetSystemMetrics(0)),int((y+.5)*65536/USER.GetSystemMetrics(1)),0,0x8001))
        time.sleep(.18)
        result['absolute_last_event_changed']=t!=last_event()
        result['absolute_match']=gui.GetCursorPos()==(x,y)
        if not active() or gui.WindowFromPoint((x,y))!=h:
            return result
        result['set_cursor_ok']=USER.SetCursorPos(x,y)
        time.sleep(.1)
        result['set_cursor_match']=gui.GetCursorPos()==(x,y)
        if result['set_cursor_match'] and active() and gui.WindowFromPoint((x,y))==h:
            send(Mouse(data=120,flags=0x800))
            time.sleep(.15)
            result['wheel']=snapshot()[1]
            if gui.GetCursorPos()==(x,y):
                USER.SetCursorPos(*old)
        return result
    finally:
        if p.poll() is None:
            p.terminate()
        p.wait(timeout=3)


if __name__=='__main__':
    with tempfile.TemporaryDirectory() as d:
        exe=Path(d)/'Fixture.exe'
        compile_fixture(exe)
        report=json.dumps([diagnose(exe) for _ in range(2)],indent=2)
        print(report)
        (HERE/'diagnosis-uia.json').write_text(report+'\n',encoding='utf-8')
