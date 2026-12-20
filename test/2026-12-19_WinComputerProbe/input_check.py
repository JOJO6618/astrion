from probe import HERE, compile_fixture, uia, owner, Path, time, sp, json, tempfile, base64


def run(exe: Path, check: Path) -> dict:
    p=sp.Popen([exe],stdin=sp.PIPE,stdout=sp.PIPE,text=True,creationflags=sp.CREATE_NO_WINDOW)
    def ask(op: str) -> str:
        print(op,file=p.stdin,flush=True)
        return p.stdout.readline().strip()
    def value() -> str:
        return base64.b64decode(ask('state').split(' ')[-1]).decode('utf-16-le')
    try:
        h,cover,edit,*_=map(int,p.stdout.readline().split())
        assert owner(h)==owner(edit)==p.pid
        uia(exe,h,p.pid,'write')
        ask('target')
        time.sleep(.25)
        before=value()
        raw=sp.check_output([check,str(h),str(edit),str(p.pid)],timeout=5,text=True,creationflags=sp.CREATE_NO_WINDOW)
        after=value()
        return {'api':raw.strip(),'before_length':len(before),'after_length':len(after),'extra_character':after.count('中')==before.count('中')+1}
    finally:
        if p.poll() is None:
            p.terminate()
        p.wait(timeout=3)


with tempfile.TemporaryDirectory() as d:
    exe=Path(d)/'Fixture.exe'
    check=Path(d)/'input_check.exe'
    compile_fixture(exe)
    sp.run(['rustc','--edition=2021','-O','-o',check,HERE/'input_check.rs'],check=True)
    report=json.dumps([run(exe,check) for _ in range(2)],indent=2)
    (HERE/'rust-input.json').write_text(report+'\n',encoding='utf-8')
    print(report)
