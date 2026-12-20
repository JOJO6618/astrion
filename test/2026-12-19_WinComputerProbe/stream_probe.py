from probe import HERE, DESKTOP, compile_fixture, owner, Path, time, sp, json, tempfile, gui


def build(out: Path) -> None:
    deps=DESKTOP/'.cache/windows-native-target/release/deps'
    args=['rustc','--edition=2021','-O','-L','dependency='+str(deps),'-o',str(out)]
    for name in ('windows','png'):
        lib=max(deps.glob('lib'+name+'-*.rlib'),key=lambda f:f.stat().st_mtime_ns)
        args.extend(['--extern',name+'='+str(lib)])
    sp.run([*args,HERE/'stream.rs'],check=True)


def run(exe: Path, stream: Path, count: int, large: bool) -> dict:
    fixture=sp.Popen([exe],stdin=sp.PIPE,stdout=sp.PIPE,text=True,creationflags=sp.CREATE_NO_WINDOW)
    readers=[]
    try:
        h,cover,edit,*_=map(int,fixture.stdout.readline().split())
        if not all(owner(k)==fixture.pid for k in (h,edit)):
            raise RuntimeError('stale')
        if large:
            gui.MoveWindow(h,90,80,1294,727,True)
        time.sleep(.2)
        for _ in range(count):
            readers.append(sp.Popen([stream,str(h),str(fixture.pid)],stdout=sp.PIPE,text=True,creationflags=sp.CREATE_NO_WINDOW))
        index=0
        start=time.monotonic()
        while any(p.poll() is None for p in readers) and time.monotonic()-start<7:
            if owner(edit)!=fixture.pid:
                raise RuntimeError('stale edit')
            gui.SendMessage(edit,12,0,'Dynamic frame '+str(index))
            index+=1
            time.sleep(.03)
        result=[]
        for p in readers:
            raw,_=p.communicate(timeout=2)
            if p.returncode:
                raise RuntimeError(p.returncode)
            result.append(json.loads(raw))
        return {'updates':index,'streams':result}
    finally:
        for p in [*readers,fixture]:
            if p.poll() is None:
                p.terminate()
            p.wait(timeout=3)


with tempfile.TemporaryDirectory() as d:
    exe=Path(d)/'Fixture.exe'
    stream=Path(d)/'stream.exe'
    compile_fixture(exe)
    build(stream)
    reports=[run(exe,stream,1,False),run(exe,stream,2,True)]
    out=json.dumps(reports,indent=2)
    (HERE/'stream.json').write_text(out+'\n',encoding='utf-8')
    print(out)
