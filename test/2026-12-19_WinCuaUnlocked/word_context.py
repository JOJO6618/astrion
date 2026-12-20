"""Use a synthetic Word selection, never an existing process or a desktop-scope action."""
import sys
import json
import time
import tempfile
from pathlib import Path
from win32com.client import dynamic
import pythoncom

HERE=Path(__file__).resolve().parent
sys.path.insert(0,str(HERE.parent/'2026-12-19_WinCuaApps'))
from targets import Cua, application, gui, owner, windows, wait_for, Target
from verify import Host,state


def selection_rect(doc):
    window=doc.ActiveWindow
    out=window.GetPoint(0,0,0,0,doc.Range(0,7))
    if not isinstance(out,tuple) or len(out)!=4:
        from win32com.client import VARIANT
        values=[VARIANT(pythoncom.VT_BYREF | pythoncom.VT_I4,0) for _ in range(4)]
        dynamic.DumbDispatch(window._oleobj_).GetPoint(*values,doc.Range(0,7))
        return [v.value for v in values]
    return list(out)


def popup_windows(t,old):
    return [h for h in windows(t.pid) if h not in old and gui.GetClassName(h) not in ('tooltips_class32','MSO_BORDEREFFECT_WINDOW_CLASS')]


def snap(c,window,with_image=False):
    window.check()
    r=c.call('get_window_state',window.window,include_accessibility_tree=True,include_screenshot=with_image,tree_format='elements',timeout_ms=7500,max_elements=1100)
    data=r.get('structuredContent',{})
    if r.get('isError') or not all(data.get(k)==v for k,v in window.window.items()):
        return {}
    return data


def test(t,c,record):
    doc=t.doc
    original=doc.Range(0,7).Font.Name
    assert doc.Application.Selection.Text=='Astrion'
    before=gui.GetWindowRect(t.h)
    d=snap(c,t,True)
    sx,sy,width,height=selection_rect(doc)
    rect=d['window_bounds']
    record['selection_size']=[width,height]
    assert width>0 and height>0
    px,py=sx+width//2,sy+height//2
    x=round((px-rect['x'])*d['screenshot_width']/rect['width'])
    y=round((py-rect['y'])*d['screenshot_height']/rect['height'])
    body=[e['screenshot_frame'] for e in d['elements'] if e['role']=='Document' and t.marker in e.get('label','')]
    record['in_body']=any(q['x']<=x<q['x']+q['w'] and q['y']<=y<q['y']+q['h'] for q in body)
    record['capture_size']=[d['screenshot_width'],d['screenshot_height']]
    assert record['in_body'] and gui.GetWindowRect(t.h)==before and doc.Application.Selection.Text=='Astrion'
    old=set(windows(t.pid))
    host=Host(c,t,record['calls'])
    fg=gui.GetForegroundWindow()
    pointer=gui.GetCursorPos()
    try:
        record['right']=host.call('click',button='right',count=1,x=x,y=y,capture_id=d['capture_id'])
        time.sleep(.28)
        record['same_front_after_right']=gui.GetForegroundWindow()==fg
        record['same_pointer_after_right']=gui.GetCursorPos()==pointer
        popups=popup_windows(t,old)
        record['popup_classes']=[gui.GetClassName(h) for h in popups]
        summaries=[]
        for h in [*popups,t.h]:
            if owner(h)!=t.pid or not gui.IsWindowVisible(h):
                continue
            target=t if h==t.h else Target('word-popup',h,'')
            data=snap(c,target)
            elements=data.get('elements',[])
            menu=[e for e in elements if e['role']=='MenuItem']
            font=[e for e in menu if e.get('label','').rstrip('… .').split('(')[0] in ('字体','Font') and e.get('enabled',True)]
            summaries.append({'class':gui.GetClassName(h),'count':len(elements),'menu_items':len(menu),'font_items':len(font)})
            if len(font)!=1 or not font[0].get('element_token'):
                continue
            target.check()
            sub=Host(c,target,record['calls'])
            try:
                record['font_click']=sub.call('click',element_token=font[0]['element_token'],button='left',count=1)
            finally:
                sub.close()
            time.sleep(.4)
            break
        record['menus']=summaries
        def dialogs():
            return [h for h in popup_windows(t,old) if gui.GetWindowText(h).strip() in ('字体','Font')]
        dialogs_now=dialogs()
        record['font_dialog']=bool(dialogs_now)
        for h in dialogs_now:
            if owner(h)==t.pid:
                gui.PostMessage(h,16,0,0)
        if dialogs_now:
            record['cancelled']=bool(wait_for(lambda:not dialogs(),2))
    finally:
        host.close()
        if owner(t.h)==t.pid:
            gui.PostMessage(t.h,31,0,0)
            for h in popup_windows(t,old):
                if gui.GetClassName(h) in ('#32770','bosa_sdm_msword','Net UI Tool Window') and gui.GetWindowText(h).strip() in ('字体','Font'):
                    gui.PostMessage(h,16,0,0)
            time.sleep(.25)
    record['document_intact']=doc.Content.Text.strip()=='AstrionProbe417' and doc.Range(0,7).Font.Name==original


if __name__=='__main__':
    report={'session':state(),'calls':[]}
    path=HERE/(sys.argv[1] if len(sys.argv)>1 else 'word-right.json')
    try:
        if report['session']=='unlocked':
            with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
                root=Path(tmp)
                with Cua(root) as c,application('word',root) as t:
                    assert c.init()['version']=='0.76.3'
                    test(t,c,report)
    finally:
        path.write_text(json.dumps(report,indent=2)+'\n')
        print(report)
