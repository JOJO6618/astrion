"""Repeat with no in-app accessibility change until the page has reported its state."""
from cua_test import (Test,Cua,DESKTOP,HERE,os,sp,time,json,Path,tempfile)


def run(tmp: Path) -> dict:
    profile=tmp/'profile'
    profile.mkdir()
    env=dict(os.environ,PROBE_DATA=str(profile))
    env.pop('ELECTRON_RUN_AS_NODE',None)
    p=sp.Popen([DESKTOP/'node_modules/electron/dist/electron.exe','--user-data-dir='+str(profile),HERE/'fixture.cjs'],env=env,stdout=sp.DEVNULL,creationflags=sp.CREATE_NO_WINDOW)
    def read(name: str) -> dict:
        deadline=time.monotonic()+8
        while time.monotonic()<deadline:
            try:
                return json.loads((profile/name).read_text(encoding='utf-8'))
            except (FileNotFoundError,json.JSONDecodeError):
                time.sleep(.05)
        raise TimeoutError(name)
    try:
        start=read('ready')
        assert start['pid']==p.pid
        with Cua(tmp) as client:
            assert client.init()['version']=='0.76.3'
            a=Test(client,p.pid,start['h'])
            time.sleep(.35)
            a.snapshot(True)
            time.sleep(.3)
            controls=a.snapshot()
            mode='foreground' if os.getenv('CUA_PROBE_FOREGROUND')=='1' else 'background'
            if mode=='foreground':
                from probe import gui, USER
                a.act('click',controls,button='left',count=1,delivery_mode='background')
                controls=a.snapshot()
                if gui.GetForegroundWindow()!=start['h'] or any(USER.GetAsyncKeyState(k)&32768 for k in (1,2,16,17,18,91,92)):
                    return {'calls':a.report,'skipped':'not foreground'}
            a.act('type_text',controls,text='UIA-中文',literal=True,delivery_mode=mode)
            if mode=='background':
                a.act('click',a.snapshot(),button='left',count=1,delivery_mode='background')
            (profile/'do-audit').touch()
            end=read('audit')
            return {'initial_a11y':start['a11y'],'calls':a.report,'typed_exact':end['exact'],'click_count':end['clicks']}
    finally:
        for k in ('enable','check','protect','quit'):
            (profile/('do-'+k)).touch()
        try:
            p.wait(timeout=5)
        except sp.TimeoutExpired:
            p.terminate()
            p.wait(timeout=3)


if __name__=='__main__':
    rows=[]
    for i in range(3):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            row=run(Path(tmp))
            print(json.dumps(row),flush=True)
            rows.append(row)
    name='cua-foreground.json' if os.getenv('CUA_PROBE_FOREGROUND')=='1' else 'cua-electron.json'
    (HERE/name).write_text(json.dumps(rows,indent=2)+'\n',encoding='utf8')
