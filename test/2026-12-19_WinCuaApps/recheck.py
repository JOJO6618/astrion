"""Recheck the failed actions after adapting Windows observation and dispatch."""
import json
import os
import time
import sys
import re
from pathlib import Path
from targets import HERE, application, Cua, gui, tempfile, wait_for
from adapter import Session


class WindowsCua(Session):
    def observe(self):
        self.read(image=True)
        row=self.log[-1]
        if row.get('degraded') or row.get('truncated'):
            self.read(timeout_ms=7500)
        elif gui.GetClassName(self.t.h)=='Chrome_WidgetWin_1':
            if not any(e['role'] in ('Edit','ComboBox','Hyperlink','CheckBox','Spinner') for e in self.elements):
                time.sleep(.3)
                self.read()

    def dispatch(self,op,control,**params):
        if control not in self.elements or control.get('is_password') or not control.get('element_token'):
            raise RuntimeError('control changed')
        payload=dict(element_token=control['element_token'],**params)
        bounds=gui.GetWindowRect(self.t.h)
        d,row=self.request(op,delivery_mode='background',**payload)
        if 'error' in row:
            print('decision',op,row['error'],d.get('effect'),str(d.get('escalation',{}).get('recommended'))[:90],flush=True)
        if row.get('error') in ('background_unavailable','background_occluded') and d.get('effect')=='refused' and d.get('escalation'):
            self.t.check()
            if gui.GetWindowRect(self.t.h)!=bounds or gui.IsIconic(self.t.h):
                raise RuntimeError('window moved')
            d,row=self.request(op,delivery_mode='foreground',**payload)
        time.sleep(.3)
        self.read(timeout_ms=2500)
        return row


def web(s,checks):
    def title(value):
        return bool(wait_for(lambda:value in gui.GetWindowText(s.t.h),.6))
    def click(label,button='left'):
        return s.dispatch('click',s.find(label=label),button=button,count=1)
    checks['page_found']=any(e.get('label')=='ButtonWeb417' for e in s.elements)
    click('CustomWeb417')
    checks['menu_open']=title('Open417')
    if checks['menu_open']:
        click('ActionWeb417')
        checks['menu_done']=title('Done417')
        if not checks['menu_done']:
            return
    click('ContextWeb417','right')
    checks['context_open']=title('Open417') and any(e.get('label')=='ActionWeb417' for e in s.elements)
    if checks['context_open']:
        click('ActionWeb417')
        checks['context_done']=title('Done417')
    click('SelectWeb417')
    options=[e for e in s.elements if e.get('label')=='Select417' and e['role'] in ('ListItem','MenuItem')]
    checks['options']=len(options)
    if len(options)==1:
        s.dispatch('click',options[0],button='left',count=1)
    checks['select_changed']=title('Select417')
    if not checks['select_changed']:
        print('choice',[(e.get('role'),e.get('actions')) for e in s.elements if 'Select417' in str(e)][:3],flush=True)


def run(kind,fn=web,output='adapted'):
    record={'app':kind,'checks':{}}
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            root=Path(tmp)
            with Cua(root) as c:
                assert c.init()['version']=='0.76.3'
                with application(kind,root) as t:
                    s=WindowsCua(c,t)
                    record['calls']=s.log
                    s.observe()
                    fn(s,record['checks'])
    except Exception as ex:
        record['error']=type(ex).__name__
        print(kind,ascii(str(ex))[:150],flush=True)
    print(kind,record['checks'],flush=True)
    (HERE/(kind+'-'+output+'.json')).write_text(json.dumps(record,indent=2)+'\n')
    return record


if __name__=='__main__':
    for app in sys.argv[1:]:
        run(app)
