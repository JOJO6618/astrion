"""Exercise a fresh instance, excluding the suspended windows Windows retains."""
import json
import psutil
from targets import HERE, Cua, gui, Target, Path, tempfile, fresh, wait_for, sp, time
from adapter import Session


def new_window():
    prior=set(psutil.pids())
    sp.Popen(['calc.exe'])
    h=wait_for(lambda:fresh({'calculatorapp.exe','calculator.exe'},prior,''))
    if not h:
        raise RuntimeError('no new instance')
    time.sleep(.25)
    return Target('calc',h,'')


def click(s,key):
    e=s.find(automation_id=key)
    _,row=s.request('click',delivery_mode='background',element_token=e['element_token'],button='left',count=1)
    row['control']=key
    time.sleep(.12 if key in ('TogglePaneButton','Standard','Energy') else .04)
    s.read(timeout_ms=3500)
    if not s.elements and s.t.process.status()!='stopped':
        s.read(timeout_ms=5000)
    if row.get('error'):
        raise RuntimeError(row['error'])


def current(s):
    rows=[e.get('automation_id') for e in s.elements if e['role']=='ListItem' and e.get('selected') and e.get('automation_id') not in ('ContentPresenter',None)]
    if len(rows)!=1:
        raise RuntimeError('cannot verify mode')
    return rows[0]


def probe(result,restore=False):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder,Cua(Path(folder)) as c:
        c.init()
        t=new_window()
        s=Session(c,t)
        result['restore_calls' if restore else 'calls']=s.log
        try:
            s.read(timeout_ms=3500)
            click(s,'TogglePaneButton')
            mode=current(s)
            if restore:
                original=result['before']
                if mode=='Standard' and original!=mode:
                    click(s,original)
                    click(s,'TogglePaneButton')
                result['restored']=current(s)==original
                click(s,'TogglePaneButton')
                return
            result['before']=mode
            click(s,'Standard' if mode!='Standard' else 'TogglePaneButton')
            result['display']=[]
            for key in ('num2Button','plusButton','num3Button','equalButton'):
                click(s,key)
                values=[e.get('label','') for e in s.elements+s.obs if isinstance(e,dict) and e.get('automation_id')=='CalculatorResults']
                result['display'].append(values)
            result['sum5']=any(v.strip().endswith('5') for v in values)
            if not result['sum5']:
                print('observations',ascii(str(s.obs))[:320])
            click(s,'TogglePaneButton')
            if current(s)!=mode:
                click(s,mode)
                click(s,'TogglePaneButton')
            result['restored']=current(s)==mode
            click(s,'TogglePaneButton')
        finally:
            if t.valid():
                gui.PostMessage(t.h,16,0,0)
            time.sleep(.4)


if __name__=='__main__':
    data={}
    try:
        probe(data)
    finally:
        try:
            if 'before' in data and not data.get('restored'):
                probe(data,True)
        finally:
            print(ascii({k:v for k,v in data.items() if not k.endswith('calls')}))
            (HERE/'calc-adapted.json').write_text(json.dumps(data,indent=2)+'\n')
