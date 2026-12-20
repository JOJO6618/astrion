"""Experimental Windows Cua adapter. Every request stays bound to the test window."""
import time
import json
import re
import win32gui as gui


class Session:
    def __init__(self, client, target):
        self.client=client
        self.t=target
        self.log=[]
        self.elements=[]
        self.rev=None

    def request(self, op, **kw):
        self.t.check()
        start=time.monotonic()
        before=gui.GetForegroundWindow()==self.t.h
        r=self.client.call(op,self.t.window,**kw)
        d=r.get('structuredContent') or {}
        error=r.get('isError') or d.get('refusal') or d.get('ok') is False
        row={'op':op,'ms':round((time.monotonic()-start)*1000),'front':[before,gui.GetForegroundWindow()==self.t.h]}
        if 'delivery_mode' in kw:
            row['delivery']=kw['delivery_mode']
        if error:
            refusal=d.get('refusal') or {}
            code=refusal.get('code') if isinstance(refusal,dict) else refusal
            row['error']=code or d.get('code') or d.get('reason') or 'refused'
            if not isinstance(row['error'],str) or not re.fullmatch('[a-zA-Z_0-9.-]+',row['error']):
                row['error']='refused'
            row['keys']=list(d)
            if self.t.kind in ('electron','chrome','edge','calc'):
                print(op,ascii(str(d))[:450],flush=True)
        for k in ('route','effect','truncated','degraded','timeout_ms','elements_complete'):
            if k in d and isinstance(d[k],(str,bool,int)):
                row[k]=d[k]
        self.log.append(row)
        return d,row

    def read(self, image=False, **extra):
        params=dict(include_screenshot=image,include_accessibility_tree=True,tree_format='elements',max_elements=800)
        params.update(extra)
        d,row=self.request('get_window_state',**params)
        if 'error' in row or not all(d.get(k)==v for k,v in self.t.window.items()):
            raise RuntimeError('window state invalid')
        self.t.check()
        self.elements=d.get('elements',[])
        self.rev=d.get('ui_tree_revision')
        self.obs=d.get('observations',[])
        row['count']=len(self.elements)
        if image:
            row['size']=[d.get('screenshot_width'),d.get('screenshot_height')]
        return self.elements

    def observe(self):
        self.read(image=True)
        first=self.log[-1]
        if first.get('degraded') or first.get('truncated'):
            self.read(timeout_ms=7500)
        elif gui.GetClassName(self.t.h)=='Chrome_WidgetWin_1' and not any(e['role']=='Document' for e in self.elements):
            time.sleep(.3)
            self.read()

    def find(self, **filters):
        items=[e for e in self.elements if all(e.get(k)==v for k,v in filters.items()) and not e.get('is_password')]
        if len(items)!=1 or not items[0].get('element_token') or items[0].get('enabled') is False:
            raise RuntimeError('no unique enabled control: '+str(filters))
        return items[0]

    def act(self, op, element, *, auto=True, **args):
        if element not in self.elements or element.get('is_password') or not element.get('element_token'):
            raise RuntimeError('stale element')
        before=gui.GetWindowRect(self.t.h)
        payload=dict(element_token=element['element_token'],**args)
        if op!='set_value':
            payload['delivery_mode']='background'
        data,row=self.request(op,**payload)
        if auto and row.get('error')=='background_unavailable' and op in ('type_text','click','press_key','hotkey','scroll') and not data.get('effect'):
            self.t.check()
            if gui.GetWindowRect(self.t.h)!=before or gui.IsIconic(self.t.h):
                raise RuntimeError('geometry changed')
            data,row=self.request(op,**dict(payload,delivery_mode='foreground'))
        self.elements=[]
        time.sleep(.28)
        return row

    def click_id(self, key):
        element=self.find(automation_id=key)
        row=self.act('click',element,button='left',count=1)
        row['control']=key
        self.read(timeout_ms=7500 if self.t.kind=='word' else 1800)
        return row
