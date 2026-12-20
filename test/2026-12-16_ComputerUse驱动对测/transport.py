"""Direct stdio children only. Do not attach to shared daemons or client profiles."""
import json
import os
from pathlib import Path
import select
import subprocess
import time
from typing import Any, Dict, List, Optional

ROOT = Path(__file__).resolve().parents[2] / '_experiments' / 'cu-mac'
FIXTURE = ROOT / 'AstrionBenchTarget.app/Contents/MacOS/AstrionBenchTarget'
BUNDLE = 'org.astrion.test.DriverComparison'
CUA = ROOT / 'cua/CuaDriver.app/Contents/MacOS/cua-driver'
OCU = ROOT / 'ocu/Open Computer Use.app/Contents/MacOS/OpenComputerUse'


def driver_env() -> Dict[str, str]:
    return dict(os.environ, CUA_DRIVER_RS_TELEMETRY_ENABLED='false',
                DO_NOT_TRACK='1', CUA_TELEMETRY='0', CUA_DRIVER_EMBEDDED='1',
                OPEN_COMPUTER_USE_VISUAL_CURSOR='0',
                OPEN_COMPUTER_USE_ALLOW_GLOBAL_POINTER_FALLBACKS='0',
                OPEN_COMPUTER_USE_VIRTUAL_DISPLAY_ENABLED='false',
                OPEN_COMPUTER_USE_DISABLE_APP_AGENT_PROXY='1',
                OPEN_COMPUTER_USE_CONFIG_FILE=str(ROOT / 'fixture-config.json'))


class Channel:
    def __init__(self, args: List[str]) -> None:
        self.buffer = b''
        self.proc = subprocess.Popen(args, env=driver_env(), stdin=subprocess.PIPE,
                                     stdout=subprocess.PIPE, bufsize=0)

    def send(self, line: str) -> None:
        self.proc.stdin.write((line + '\n').encode())

    def receive(self, timeout: float = 9.0) -> Dict[str, Any]:
        deadline = time.monotonic() + timeout
        while b'\n' not in self.buffer:
            if not select.select([self.proc.stdout], [], [], max(0, deadline - time.monotonic()))[0]:
                raise TimeoutError('stdio timeout')
            data = os.read(self.proc.stdout.fileno(), 65536)
            if not data:
                raise RuntimeError(f'peer closed, status={self.proc.poll()}')
            self.buffer += data
            if len(self.buffer) > 16_777_216:
                raise RuntimeError('unexpected frame size')
        line, self.buffer = self.buffer.split(b'\n', 1)
        return json.loads(line)

    def close(self) -> None:
        self.proc.stdin.close()
        try:
            self.proc.wait(timeout=2)
        except subprocess.TimeoutExpired:
            self.proc.terminate()
            try:
                self.proc.wait(timeout=2)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
        self.proc.stdout.close()

    def __enter__(self) -> 'Channel':
        return self

    def __exit__(self, *args: Any) -> None:
        self.close()


class MCP(Channel):
    def __init__(self, kind: str) -> None:
        self.kind = kind
        self.seq = 0
        args = {'cua': [str(CUA), 'mcp', '--direct', '--embedded'],
                'ocu': [str(OCU), 'mcp']}[kind]
        super().__init__(args)

    def request(self, method: str, params: Dict[str, Any]) -> Dict[str, Any]:
        self.seq += 1
        self.send(json.dumps(dict(jsonrpc='2.0', id=self.seq, method=method, params=params)))
        for _ in range(24):
            reply = self.receive()
            if 'method' in reply and 'id' in reply:
                raise RuntimeError('caller approval or unsupported client request required')
            if reply.get('id') == self.seq:
                if 'error' in reply:
                    return {'isError': True, 'content': [{'type': 'text', 'text': reply['error']['message']}]}
                return reply['result']
        raise RuntimeError('missing correlated reply')

    def discover(self) -> Dict[str, Any]:
        info = self.request('initialize', {'protocolVersion': '2025-03-26', 'capabilities': {},
                                          'clientInfo': {'name': 'AstrionFixture', 'version': '1'}})
        self.version = info['serverInfo']
        self.send(json.dumps(dict(jsonrpc='2.0', method='notifications/initialized', params={})))
        return {t['name']: t['inputSchema'] for t in self.request('tools/list', {})['tools']}

    def call(self, name: str, args: Optional[Dict[str, Any]] = None) -> Dict[str, Any]:
        return self.request('tools/call', {'name': name, 'arguments': args or {}})


def text(result: Dict[str, Any]) -> str:
    return '\n'.join(p['text'] for p in result.get('content', []) if p.get('type') == 'text')
