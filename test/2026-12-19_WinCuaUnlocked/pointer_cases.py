"""Cua-only mouse dispatch on the self-owned WinForms fixture; observe native events."""
import sys
import time
import subprocess as sp
from pathlib import Path
from text_cases import HERE, Host, Cua, Target, state, tempfile, gui, json, owner
from probe import compile_fixture
from targets import windows


def exercise(c, exe, covered):
    report={'session':state(),'covered':covered,'calls':[]}
    if report['session']!='unlocked':
        return report
    p=sp.Popen([exe],stdin=sp.PIPE,stdout=sp.PIPE,text=True,creationflags=sp.CREATE_NO_WINDOW)
    def cmd(op):
        print(op,file=p.stdin,flush=True)
        return p.stdout.readline().strip()
    def counters():
        return list(map(int,cmd('state').split(' ')[:5]))
    try:
        h,cover,edit,button,*_=map(int,p.stdout.readline().split())
        assert all(owner(k)==p.pid for k in (h,cover,edit,button))
        target=Target('fixture',h,'Astrion synthetic probe')
        cmd('cover' if covered else 'side')
        time.sleep(.3)
        host=Host(c,target,report['calls'])
        def capture():
            target.check()
            d=c.call('get_window_state',target.window,include_screenshot=True,include_accessibility_tree=True,tree_format='elements',timeout_ms=2500)['structuredContent']
            assert d['window_id']==h and d['pid']==p.pid and d['screenshot_width']==500 and d['screenshot_height']==350
            return d
        def action(op,**kw):
            before=gui.GetForegroundWindow()
            ptr=gui.GetCursorPos()
            reply=host.call(op,**kw)
            time.sleep(.2)
            report.setdefault('boundaries',[]).append({'op':op,'reply':reply,'same_front':before==gui.GetForegroundWindow(),'same_pointer':ptr==gui.GetCursorPos()})
        try:
            d=capture()
            btn,=[e for e in d['elements'] if e.get('automation_id')=='ok']
            r=btn['screenshot_frame']
            x,y=r['x']+r['w']//2,r['y']+r['h']//2
            report['occluded_at_start']=gui.WindowFromPoint(gui.ClientToScreen(h,(84,84)))!=button
            action('click',x=x,y=y,capture_id=d['capture_id'],button='left',count=1)
            report['clicks']=counters()[0]
            capture()
            action('scroll',x=100,y=280,amount=1,direction='up',by='line')
            report['wheel']=counters()[1]
            capture()
            action('drag',from_x=100,from_y=280,to_x=220,to_y=280,button='left',duration_ms=320,steps=20)
            report['drag_dx']=counters()[2]
            d=capture()
            action('click',x=110,y=280,capture_id=d['capture_id'],button='right',count=1)
            menu=[m for m in windows(p.pid) if gui.GetClassName(m)=='#32768']
            report['menus']=len(menu)
            if len(menu)==1:
                target.check()
                host.observe()
                items=[e for e in host.elements if e['role']=='MenuItem' and e.get('label')=='Probe command']
                if len(items)==1:
                    action('click',element_token=items[0]['element_token'],button='left',count=1)
                if owner(menu[0])==p.pid:
                    gui.PostMessage(h,31,0,0)
            report['final']=counters()
        finally:
            host.close()
    finally:
        if p.poll() is None:
            p.terminate()
        p.wait(timeout=3)
    return report


if __name__=='__main__':
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root=Path(tmp)
        exe=root/'Fixture.exe'
        compile_fixture(exe)
        for covered in (False,True):
            with Cua(root) as c:
                assert c.init()['version']=='0.76.3'
                result=exercise(c,exe,covered)
                name='covered' if covered else 'visible'
                (HERE/('pointer-'+name+'.json')).write_text(json.dumps(result,indent=2)+'\n')
                print(name,result.get('final'),[(i['op'],i['mode'],i.get('code'),i.get('route')) for i in result['calls']],flush=True)
