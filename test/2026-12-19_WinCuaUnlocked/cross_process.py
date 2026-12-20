"""Repeat wheel experiment across separate synthetic apps. Never send outside the pair."""
from wheel import HERE, Cua, Target, Host, state, gui, owner, sp, json, tempfile, Path, time, wait_for, compile_fixture, WheelGuard


class App:
    def __init__(self,exe):
        self.p=sp.Popen([exe],stdin=sp.PIPE,stdout=sp.PIPE,text=True,creationflags=sp.CREATE_NO_WINDOW)
        h,self.cover,*_=map(int,self.p.stdout.readline().split())
        self.target=Target('fixture',h,'Astrion synthetic probe')
        assert self.target.pid==owner(self.cover)==self.p.pid

    def command(self,op):
        print(op,file=self.p.stdin,flush=True)
        return self.p.stdout.readline().strip()

    def wheel(self):
        return list(map(int,self.command('wheel').split()))

    def close(self):
        if self.p.poll() is None:
            self.p.terminate()
        self.p.wait(timeout=3)


def run(c,exe,guard):
    record={'session':state(),'guarded':guard,'calls':[]}
    if record['session']!='unlocked':
        return record
    a=App(exe)
    second=None
    try:
        second=App(exe)
        t=a.target
        b=second.target
        record['distinct_pid']=t.pid!=b.pid
        assert record['distinct_pid'] and gui.GetWindowRect(t.h)==gui.GetWindowRect(b.h)
        c.call('bring_to_front',b.window)
        point=gui.ClientToScreen(t.h,(100,250))
        if not wait_for(lambda:gui.GetForegroundWindow()==b.h and gui.WindowFromPoint(point)==b.h,1):
            record['skip']='second window not in front'
            return record
        host=Host(WheelGuard(c,t,b.h,point,record),t,record['calls'])
        try:
            snap=c.call('get_window_state',t.window,include_screenshot=True,tree_format='elements')['structuredContent']
            assert snap['window_id']==t.h and snap['screenshot_width']==500 and snap['screenshot_height']==350
            b.check()
            assert gui.WindowFromPoint(point)==b.h
            record['reply']=host.call('scroll',direction='up',amount=1,by='line',x=100,y=280)
            time.sleep(.25)
            record['first_app']=a.wheel()
            record['second_app']=second.wheel()
            if gui.GetForegroundWindow()==t.h and b.valid():
                c.call('bring_to_front',b.window)
            record['front_after_restore']=bool(wait_for(lambda:gui.GetForegroundWindow()==b.h,.6))
        finally:
            host.close()
    finally:
        if second:
            second.close()
        a.close()
    return record


if __name__=='__main__':
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root=Path(tmp)
        exe=root/'Fixture.exe'
        compile_fixture(exe)
        data=[]
        for guard in (False,True)*3:
            with Cua(root) as c:
                c.init()
                row=run(c,exe,guard)
                print(guard,row.get('session'),row.get('first_app'),row.get('second_app'),row.get('front_after_restore'),flush=True)
                data.append(row)
                (HERE/'cross-process.json').write_text(json.dumps(data,indent=2)+'\n')
                if row['session']!='unlocked':
                    break
