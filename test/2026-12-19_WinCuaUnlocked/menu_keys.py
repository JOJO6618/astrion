"""Standard-menu target verification, then Cua keyboard navigation. Only our test process."""
import ctypes as ct
from ctypes import wintypes as w
from native_menu import App,HERE,Cua,Host,state,gui,owner,json,tempfile,Path,time,wait_for,compile_fixture,windows

user=ct.windll.user32
user.GetMenuStringW.argtypes=[w.HMENU,w.UINT,w.LPWSTR,ct.c_int,w.UINT]
user.GetMenuState.argtypes=[w.HMENU,w.UINT,w.UINT]
user.GetMenuItemCount.argtypes=[w.HMENU]


def verify(h,t):
    if owner(h)!=t.pid or gui.GetClassName(h)!='#32768' or not gui.IsWindowVisible(h):
        return None
    menu=gui.SendMessage(h,0x1e1,0,0)
    buf=ct.create_unicode_buffer(100)
    if not menu or user.GetMenuItemCount(menu)!=1:
        return None
    user.GetMenuStringW(menu,0,buf,100,0x400)
    if buf.value!='Probe command':
        return None
    return bool(user.GetMenuState(menu,0,0x400)&0x80)


def run(c,exe):
    result={'session':state(),'calls':[]}
    if result['session']!='unlocked':
        return result
    a=App(exe)
    t=a.target
    host=Host(c,t,result['calls'])
    try:
        c.call('bring_to_front',t.window)
        if not wait_for(lambda:gui.GetForegroundWindow()==t.h,1):
            result['skip']='activation failed'
            return result
        d=c.call('get_window_state',t.window,tree_format='elements',include_screenshot=True)['structuredContent']
        assert d['screenshot_width']==500 and d['screenshot_height']==350
        host.call('click',x=110,y=280,button='right',count=1,capture_id=d['capture_id'])
        pop=wait_for(lambda:[h for h in windows(t.pid) if gui.GetClassName(h)=='#32768'],1) or []
        result['popups']=len(pop)
        if len(pop)==1:
            h=pop[0]
            highlight=verify(h,t)
            result['verified_item']=highlight is not None
            if highlight is False and gui.GetForegroundWindow()==t.h:
                result['down']=host.call('press_key',key='down')
                time.sleep(.18)
            result['highlighted']=verify(h,t)
            if result['highlighted'] and gui.GetForegroundWindow()==t.h:
                result['enter']=host.call('press_key',key='return')
                time.sleep(.25)
            result['closed']=not gui.IsWindowVisible(h) if gui.IsWindow(h) else True
            if not result['closed']:
                gui.PostMessage(t.h,31,0,0)
        result['opened'],result['chosen']=map(int,a.command('state').split()[3:5])
        return result
    finally:
        host.close()
        a.close()


if __name__=='__main__':
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root=Path(tmp)
        exe=root/'Fixture.exe'
        compile_fixture(exe)
        with Cua(root) as c:
            c.init()
            row=run(c,exe)
            print(row)
            (HERE/'menu-keys.json').write_text(json.dumps(row,indent=2)+'\n')
