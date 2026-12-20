"""Exercise scoped window messages only on handles returned by the new child."""
from probe import (HERE,USER,compile_fixture,gui,owner,uia,time,sp,tempfile,Path,json,base64,win32process,c)


def test(exe: Path) -> dict:
    p=sp.Popen([exe],stdin=sp.PIPE,stdout=sp.PIPE,text=True,creationflags=sp.CREATE_NO_WINDOW)
    def cmd(op: str) -> str:
        print(op,file=p.stdin,flush=True)
        return p.stdout.readline().strip()
    def state() -> list:
        row=cmd('state').split(' ')
        return [*map(int,row[:6]),base64.b64decode(row[6]).decode('utf-16-le')]
    def msg(win: int,code: int,a: int=0,b: int=0) -> None:
        if owner(win)!=p.pid or win not in (h,edit,button):
            raise RuntimeError('stale')
        gui.SendMessageTimeout(win,code,a,b,2,600)
    def xy(x: int,y: int) -> int:
        return x | (y<<16)
    try:
        h,cover,edit,button,*_=map(int,p.stdout.readline().split())
        cmd('cover')
        time.sleep(.25)
        result={'foreground_before':gui.GetForegroundWindow()==h}
        msg(edit,0xb1,0,-1)
        result['selected']=state()[5]
        text='电脑操作 Win 🧪'
        data=text.encode('utf-16-le')
        for i in range(0,len(data),2):
            msg(edit,0x102,int.from_bytes(data[i:i+2],'little'),1)
        result['unicode']=state()[6]==text
        msg(button,0xf5)
        result['click_count']=state()[0]
        msg(h,0x20a,120<<16,xy(*gui.ClientToScreen(h,(100,250))))
        result['wheel']=state()[1]
        msg(h,0x201,1,xy(100,250))
        try:
            for x in range(110,221,10):
                msg(h,0x200,1,xy(x,250))
        finally:
            msg(h,0x202,0,xy(220,250))
        result['drag_dx']=state()[2]
        result['foreground_after']=gui.GetForegroundWindow()==h
        if owner(h)==p.pid:
            gui.PostMessage(h,0x7b,h,xy(*gui.ClientToScreen(h,(100,250))))
        time.sleep(.22)
        menus=[]
        gui.EnumWindows(lambda win,_:menus.append(win) if owner(win)==p.pid and gui.GetClassName(win)=='#32768' and gui.IsWindowVisible(win) else None,None)
        result['popup_count']=len(menus)
        if len(menus)==1 and owner(menus[0])==p.pid:
            result['menu_thread_matches']=win32process.GetWindowThreadProcessId(menus[0])==win32process.GetWindowThreadProcessId(h)
            for key in (40,13):
                if owner(menus[0])==p.pid:
                    gui.PostMessage(menus[0],0x100,key,1)
                    gui.PostMessage(menus[0],0x101,key,0xc0000001)
                time.sleep(.08)
            if owner(menus[0])==p.pid:
                gui.PostMessage(h,0x1f,0,0)
        result['menu_open_and_chosen']=state()[3:5]
        cmd('side')
        result['uia']=uia(exe,h,p.pid,'write')
        time.sleep(.25)
        result['uia_count_delta']=state()[0]-result['click_count']
        result['uia_text_exact']=state()[6]=='UIA-中文'
        result['target_active_after_uia']=gui.GetForegroundWindow()==h
        cmd('side')
        time.sleep(.18)
        result['focus_mismatch']=gui.GetForegroundWindow()!=h
        result['same_pid_foreground']=owner(gui.GetForegroundWindow())==p.pid
        return result
    finally:
        if p.poll() is None:
            p.terminate()
        p.wait(timeout=3)


if __name__=='__main__':
    with tempfile.TemporaryDirectory() as d:
        exe=Path(d)/'Fixture.exe'
        compile_fixture(exe)
        report=json.dumps([test(exe) for _ in range(3)],indent=2)
        print(report)
        (HERE/'targeted.json').write_text(report+'\n',encoding='utf-8')
