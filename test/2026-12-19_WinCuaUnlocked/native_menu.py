"""Resolve an owned standard #32768 menu as an independent Cua window."""
from cross_process import App, HERE, Cua, Host, Target, owner, state, gui, Path, tempfile, time, json, wait_for, compile_fixture
from targets import windows


def exercise(c,exe):
    row={'session':state(),'calls':[]}
    if row['session']!='unlocked':
        return row
    app=App(exe)
    t=app.target
    host=Host(c,t,row['calls'])
    def menus():
        return [h for h in windows(t.pid) if gui.GetClassName(h)=='#32768']
    try:
        time.sleep(.25)
        d=c.call('get_window_state',t.window,include_screenshot=True,tree_format='elements')['structuredContent']
        assert d['window_id']==t.h and d['screenshot_width']==500 and d['screenshot_height']==350
        row['right']=host.call('click',x=110,y=280,count=1,button='right',capture_id=d['capture_id'])
        popups=wait_for(menus,1) or []
        row['popup_count']=len(popups)
        if len(popups)==1 and owner(popups[0])==t.pid:
            popup=Target('native-menu',popups[0],'')
            r=c.call('get_window_state',popup.window,include_screenshot=False,tree_format='elements',include_accessibility_tree=True)
            data=r.get('structuredContent',{})
            items=[e for e in data.get('elements',[]) if e.get('label')=='Probe command' and e.get('element_token')]
            row['menu_read']={'items':len(items),'total':len(data.get('elements',[])),'error':bool(r.get('isError'))}
            if len(items)==1 and all(data.get(k)==v for k,v in popup.window.items()):
                sub=Host(c,popup,row['calls'])
                try:
                    row['invoke']=sub.call('click',button='left',count=1,element_token=items[0]['element_token'])
                finally:
                    sub.close()
                time.sleep(.25)
            row['menu_closed']=not menus()
            if menus():
                gui.PostMessage(t.h,31,0,0)
            row['opened'],row['chosen']=map(int,app.command('state').split()[3:5])
    finally:
        host.close()
        app.close()
    return row


if __name__=='__main__':
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root=Path(tmp)
        exe=root/'Fixture.exe'
        compile_fixture(exe)
        with Cua(root) as c:
            c.init()
            row=exercise(c,exe)
            print(row)
            (HERE/'native-menu.json').write_text(json.dumps(row,indent=2)+'\n')
