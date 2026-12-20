from probe import (HERE, DESKTOP, USER, owner, rect, compile_fixture, uia, capture, Path,
                   c, time, tempfile, os, json, sp, gui)


def run(tmp: Path, exe: Path, scale: float) -> dict:
    tmp.mkdir()
    electron = DESKTOP / 'node_modules/electron/dist/electron.exe'
    env = dict(os.environ, PROBE_DATA=str(tmp))
    env.pop('ELECTRON_RUN_AS_NODE', None)
    p = sp.Popen([electron, '--user-data-dir='+str(tmp),'--force-device-scale-factor='+str(scale),HERE/'fixture.cjs'],
                 env=env,stdin=sp.PIPE,text=True,stdout=sp.DEVNULL,creationflags=sp.CREATE_NO_WINDOW)
    def ask(op: str) -> dict:
        if op!='ready':
            (tmp/('do-'+op)).touch()
        start=time.monotonic()
        while time.monotonic()-start<9 and p.poll() is None:
            try:
                return json.loads((tmp/op).read_text(encoding='utf-8'))
            except (FileNotFoundError, json.JSONDecodeError):
                time.sleep(.04)
        raise RuntimeError((op,p.poll()))
    try:
        ready=ask('ready')
        h=ready.pop('h')
        pid=ready.pop('pid')
        if pid!=p.pid or owner(h)!=pid:
            raise RuntimeError('invalid identity')
        data={'start':ready, 'dwm':rect(h), 'origin':gui.ClientToScreen(h,(0,0))}
        wid=f'{h}:{pid}'
        time.sleep(.2)
        data['initial_tree']=uia(exe,h,pid,'read')
        data['wgc']=capture('window',wid)[0]
        data['normal']=uia(exe,h,pid,'write')
        time.sleep(.25)
        data['normal_result']=ask('enable')
        time.sleep(.55)
        data['enabled']=uia(exe,h,pid,'write')
        time.sleep(.3)
        data['enabled_result']=ask('check')
        ask('protect')
        affinity=c.c_uint()
        if USER.GetWindowDisplayAffinity(h,c.byref(affinity)):
            data['display_affinity']=affinity.value
        if scale==1:
            data['protected_wgc']=capture('window',wid)[0]
        return data
    finally:
        if p.poll() is None:
            (tmp/'do-quit').touch()
            try:
                p.wait(timeout=5)
            except sp.TimeoutExpired:
                p.terminate()
                p.wait(timeout=3)


with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
    root=Path(folder)
    exe=root/'Fixture.exe'
    compile_fixture(exe)
    reports=[]
    for i,scale in enumerate((1,1.5)):
        reports.append(run(root/str(i),exe,scale))
        (HERE/'electron.json').write_text(json.dumps(reports,indent=2)+'\n',encoding='utf-8')
        print(json.dumps(reports[-1]))
