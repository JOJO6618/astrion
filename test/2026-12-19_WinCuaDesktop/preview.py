"""Bounded primary-monitor WGC sample using the previous Rust measurement loop."""
import json
from pathlib import Path
import subprocess as sp
import tempfile
from desktop import HERE, Lab, require, run, sync


def build(tmp: Path) -> None:
    src = (HERE.parent/'2026-12-19_WinComputerProbe/stream.rs').read_text(encoding='utf8')
    changes = {
        'interop.CreateForWindow(hwnd)?': 'interop.CreateForMonitor(MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY))?',
        'assert!(owner!=0 && owner==pid);': '''assert!(owner!=0 && owner==pid);
        assert_eq!(unsafe { GetForegroundWindow() },hwnd);''',
        'if previous!=data': '''for (x,y) in [(12,12),(desc.Width-13,desc.Height-13)] {
            let offset=((y*desc.Width+x)*4) as usize;
            assert_eq!(data[offset..offset+3], [25u8,69,111]);
        }
        if previous!=data''',
    }
    for old, new in changes.items():
        require(src.count(old) == 1, 'unexpected measurement source')
        src = src.replace(old,new)
    src = '''use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
''' + src
    (tmp/'monitor.rs').write_text(src,encoding='utf8')
    deps = HERE.parents[1]/'desktop-electron/.cache/windows-native-target/release/deps'
    args = ['rustc','--edition=2021','-O','-L','dependency='+str(deps),'-o',str(tmp/'monitor.exe')]
    for name in ('windows','png'):
        lib = max(deps.glob('lib'+name+'-*.rlib'),key=lambda f:f.stat().st_mtime_ns)
        args.extend(['--extern',name+'='+str(lib)])
    sp.run([*args,tmp/'monitor.rs'],check=True,cwd=tmp)


class Preview(Lab):
    def run(self) -> dict:
        # Distinguish switching scopes from spending an admitted reference.
        fresh = self.snapshot('unclicked',small=True)
        require(fresh, 'missing desktop capture')
        self.snapshot('single',window=True)
        self.action('fresh_after_window',ref=fresh,small=True)
        self.action('reuse_after_click',ref=fresh,small=True)
        self.check()
        self.command('animate')
        self.check()
        stream = sp.Popen([Path(self.proc.args[0]).with_name('monitor.exe'),str(self.main),str(self.proc.pid)],
                          stdout=sp.PIPE, text=True, creationflags=sp.CREATE_NO_WINDOW)
        try:
            while stream.poll() is None:
                self.check()
                sync()
            require(stream.returncode == 0, 'monitor sample failed')
            stats = json.loads(stream.stdout.read())
        finally:
            if stream.poll() is None:
                stream.terminate()
                stream.wait(3)
        return dict(stream=stats,frames=self.frames,actions=self.actions)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        build(Path(tmp))
        report = run(Path(tmp),Preview)
    print(report['stream'])
    (HERE/'preview-results.json').write_text(json.dumps(report,indent=2)+'\n',encoding='utf8')
