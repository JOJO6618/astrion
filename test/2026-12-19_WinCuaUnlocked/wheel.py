"""Compare occluded wheel delivery with and without verifying the point after activation."""
from pointer_cases import HERE, compile_fixture, Cua, Path, Host, Target, state, gui, owner, sp, json, tempfile, time, windows
from targets import wait_for


class WheelGuard:
    def __init__(self,c,t,cover,point,row):
        self.c,self.t,self.cover,self.point,self.row=c,t,cover,point,row

    def call(self,op,window,**params):
        self.t.check()
        assert self.t.window==window
        if op=='scroll' and params.get('delivery_mode')=='foreground':
            before=gui.GetForegroundWindow()
            assert state()=='unlocked' and gui.WindowFromPoint(self.point) in (self.cover,self.t.h)
            if self.row['guarded'] and gui.WindowFromPoint(self.point)!=self.t.h:
                activation=self.c.call('bring_to_front',window)
                self.row['activation_error']=bool(activation.get('isError'))
                def hit():
                    return gui.GetForegroundWindow()==self.t.h and gui.WindowFromPoint(self.point)==self.t.h
                self.row['hit']=bool(wait_for(hit,.75))
                if not self.row['hit']:
                    return {'isError':True,'structuredContent':{'code':'no_verified_hit'}}
                self.t.check()
                if not hit() or state()!='unlocked':
                    raise RuntimeError('changed before send')
            result=self.c.call(op,window,**params)
            time.sleep(.2)
            if before==self.cover and gui.GetForegroundWindow()==self.t.h and owner(self.cover)==self.t.pid:
                self.c.call('bring_to_front',{'pid':self.t.pid,'window_id':self.cover})
            self.row['front_at_exit']=gui.GetForegroundWindow()==before
            return result
        return self.c.call(op,window,**params)


def sample(c,exe,guarded):
    row={'session':state(),'guarded':guarded,'calls':[]}
    if row['session']!='unlocked':
        return row
    p=sp.Popen([exe],stdin=sp.PIPE,stdout=sp.PIPE,text=True,creationflags=sp.CREATE_NO_WINDOW)
    def cmd(op):
        print(op,file=p.stdin,flush=True)
        return p.stdout.readline().strip()
    try:
        h,cover,*_=map(int,p.stdout.readline().split())
        t=Target('fixture',h,'Astrion synthetic probe')
        assert t.pid==owner(cover)==p.pid
        cmd('cover')
        time.sleep(.16)
        point=gui.ClientToScreen(h,(100,250))
        if not (gui.GetForegroundWindow()==cover and gui.WindowFromPoint(point)==cover):
            c.call('bring_to_front',{'pid':p.pid,'window_id':cover})
            time.sleep(.16)
        if gui.WindowFromPoint(point)!=cover or gui.GetForegroundWindow()!=cover:
            row['skip']='cover not active'
            return row
        host=Host(WheelGuard(c,t,cover,point,row),t,row['calls'])
        try:
            d=c.call('get_window_state',t.window,include_screenshot=True,include_accessibility_tree=True,tree_format='elements')['structuredContent']
            assert d['window_id']==h and d['screenshot_width']==500 and d['screenshot_height']==350
            row['reply']=host.call('scroll',x=100,y=280,direction='up',amount=1,by='line')
            time.sleep(.15)
            row['target'],row['cover']=map(int,cmd('wheel').split())
        finally:
            host.close()
    finally:
        if p.poll() is None:
            p.terminate()
        p.wait(timeout=3)
    return row


if __name__=='__main__':
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root=Path(tmp)
        exe=root/'Fixture.exe'
        compile_fixture(exe)
        rows=[]
        for guard in (False,True)*3:
            with Cua(root) as c:
                c.init()
                result=sample(c,exe,guard)
                print({k:v for k,v in result.items() if k not in ('calls','reply')},flush=True)
                rows.append(result)
                (HERE/'wheel.json').write_text(json.dumps(rows,indent=2)+'\n')
                if result['session']!='unlocked':
                    break
