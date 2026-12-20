"""Compare only two child processes that load the same image and use identical titles."""
from probe import HERE, compile_fixture, owner, Path, sp, json, tempfile, gui, c, USER
from ctypes import wintypes as w


def inspect(p: sp.Popen) -> tuple:
    k=c.windll.kernel32
    handle=w.HANDLE(int(p._handle))
    ticks=(c.c_uint64*4)()
    if not k.GetProcessTimes(handle,*(c.byref(ticks,i*8) for i in range(4))):
        raise RuntimeError('creation time')
    name=c.create_unicode_buffer(32768)
    size=w.DWORD(len(name))
    if not k.QueryFullProcessImageNameW(handle,0,name,c.byref(size)):
        raise RuntimeError('image name')
    h,cover,*_=map(int,p.stdout.readline().split())
    if not owner(h)==owner(cover)==p.pid:
        raise RuntimeError('wrong process')
    return name.value,ticks[0],p.pid,h,cover


def main(exe: Path) -> dict:
    processes=[]
    try:
        for _ in range(2):
            processes.append(sp.Popen([exe],stdin=sp.PIPE,stdout=sp.PIPE,text=True,creationflags=sp.CREATE_NO_WINDOW))
        a,b=map(inspect,processes)
        handles=[*a[3:],*b[3:]]
        visible=[h for h in handles if owner(h)!=a[2]]
        data={'same_image':a[0]==b[0], 'distinct_started':a[1]!=b[1], 'distinct_pid':a[2]!=b[2],
              'unique_hwnds':len(set(handles)), 'title_count':len({gui.GetWindowText(h) for h in handles}),
              'synthetic_self_exclusion_kept_only_peer':visible==list(b[3:])}
        processes[0].terminate()
        processes[0].wait(timeout=3)
        data['old_windows_gone']=all(not gui.IsWindow(h) for h in a[3:])
        data['peer_intact']=all(owner(h)==b[2] for h in b[3:])
        return data
    finally:
        for p in processes:
            if p.poll() is None:
                p.terminate()
            p.wait(timeout=3)


with tempfile.TemporaryDirectory() as d:
    exe=Path(d)/'Fixture.exe'
    compile_fixture(exe)
    report=json.dumps(main(exe),indent=2)
    (HERE/'identity.json').write_text(report+'\n',encoding='utf-8')
    print(report)
