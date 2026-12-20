"""Protocol-2 packaged driver, isolated state. Do not persist tool payloads."""
import hashlib
import json
import os
from pathlib import Path
import queue
import subprocess as sp
import sys
import tempfile
import threading

HERE = Path(__file__).resolve().parent
sys.path.extend(str(HERE.parent / ('2026-12-19_' + name)) for name in ('WinComputerProbe', 'WinCuaApps'))
from cua_mcp import Cua

DRIVER = HERE.parents[1] / 'output/windows-electron/build/win-unpacked/resources/computer-use/cua-driver.exe'
SHA = '78d3264a196da0f16cb71673bf8cf2ac0d36f5e2ed1be6ec32bfa3a6f3b96362'


class DesktopClient(Cua):
    def __init__(self, tmp: Path, installed=False):
        manifest = json.loads(DRIVER.with_name('driver.json').read_bytes())
        if manifest['protocol'] != 2 or not SHA == manifest['sha256'] == hashlib.sha256(DRIVER.read_bytes()).hexdigest():
            raise ValueError('unexpected driver')
        env = {k: os.environ[k] for k in ('SystemRoot', 'WINDIR', 'PATH', 'COMSPEC', 'PATHEXT', 'SystemDrive')}
        env.update(CUA_DRIVER_RS_TELEMETRY_ENABLED='false', DO_NOT_TRACK='1', CUA_TELEMETRY='0', CUA_DRIVER_EMBEDDED='1')
        for key in ('TEMP', 'TMP', 'HOME', 'USERPROFILE', 'LOCALAPPDATA', 'APPDATA'):
            env[key] = str(tmp)
        if installed:
            for key in ('USERPROFILE', 'LOCALAPPDATA', 'APPDATA', 'ProgramFiles', 'ProgramFiles(x86)', 'ProgramData'):
                env[key] = os.environ[key]
        self.io = sp.Popen([DRIVER, 'mcp', '--direct', '--embedded', '--no-overlay'], cwd=tmp, env=env,
                           stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.DEVNULL, creationflags=sp.CREATE_NO_WINDOW)
        self.lines = queue.Queue()
        self.seq = 0
        threading.Thread(target=self.read, daemon=True).start()

    def init(self) -> dict:
        info = super().init()
        if info.get('astrionWindows') != 2 or info['version'] != '0.76.3':
            raise ValueError('unexpected handshake')
        return info

    def request(self, name: str, **args) -> dict:
        return self.rpc('tools/call', {'name': name, 'arguments': dict(session='astrion-desktop-lab', **args)})


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp, DesktopClient(Path(tmp)) as client:
        print(client.init(), len(client.tools))
        for name in ('get_desktop_state', 'click', 'scroll', 'drag', 'press_key', 'hotkey', 'type_text',
                     'get_window_state', 'get_cursor_position', 'list_apps', 'list_windows', 'launch_app', 'start_session'):
            schema = client.tools.get(name, {})
            print(name, schema.get('required'), list(schema.get('properties', {})))
        print({k: v for k, v in client.tools['click']['properties'].items() if k in ('scope', 'target', 'delivery_mode')})
