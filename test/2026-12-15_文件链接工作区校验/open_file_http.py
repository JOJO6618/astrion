"""Exercise the Host gateway and native file routes without launching a GUI."""
from __future__ import annotations

import json
import os
import socket
import sys
import tempfile
import unittest
from http.client import HTTPResponse
from pathlib import Path
from urllib.parse import urlsplit

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / '2026-11-25_Rust项目存储'))
from project_storage_roundtrip import ROOT, fixture_environment, login, request, rust

EXE = 'astrion-headless.exe' if os.name == 'nt' else 'astrion-headless'
BINARY = Path(os.environ.get('ASTRION_HEADLESS_BIN', ROOT / 'backend-rust/target/debug' / EXE))
OPEN = '/api/system/open-file'
PAYLOAD = {'path': 'missing-report.md'}


class NativeFileTest(unittest.TestCase):
    def test_root_recheck(self) -> None:
        with tempfile.TemporaryDirectory(dir=HERE) as folder:
            temp = Path(folder).resolve()
            env = fixture_environment(temp)
            env['ASTRION_RESOURCE_ROOT'] = str(ROOT)
            project = temp / '项目 files'
            project.mkdir()
            registry = Path(env['HOST_WORKSPACES_FILE'])
            entries = json.loads(registry.read_text(encoding='utf-8'))
            entries['workspaces'].append({'workspace_id': 'demo', 'path': str(project)})
            registry.write_text(json.dumps(entries), encoding='utf-8')
            log = Path(env['LOGS_DIR']) / 'native_actions.log'
            with rust(env, BINARY, 'http://127.0.0.1:9/unused', temp / 'test.log', web=True) as base:
                headers = {**login(base), 'X-Astrion-Workspace-Id': 'demo'}
                for url in (OPEN, '/api/system/save-file', '/api/project/open-file-with-app'):
                    result, _ = request(base, url, method='POST', payload=PAYLOAD,
                                        headers=headers, status=404 if url != '/api/project/open-file-with-app' else 400)
                    self.assertIn(result['error'], ('文件不存在', '未选择应用'))
                self.assertFalse(log.exists())
                for change, status, fragment, stage in [
                    ('move', 404, '找不到工作区目录', 'canonicalize'),
                    ('file', 409, '不再指向目录', 'metadata'),
                    ('link', 409, '工作区目录已变更', 'identity'),
                ]:
                    if os.name == 'nt' and change == 'link':
                        continue  # Windows directory links can require elevated privileges.
                    with self.subTest(change=change):
                        self.check_change(base, headers, project, change, status, fragment)
                        event = json.loads(log.read_text(encoding='utf-8').splitlines()[-1])
                        self.assertEqual(event['stage'], stage)
                        self.assertEqual(event['workspace_id'], 'demo')
                        self.assertTrue(event['registered_root'].endswith(project.name))
                        self.assertNotIn(PAYLOAD['path'], str(event))
                        if change == 'move':
                            self.assertIsInstance(event['os_error'], int)
                        if change == 'link':
                            self.assertNotEqual(event['registered_root'], event['resolved_root'])
                        result, _ = request(base, OPEN, method='POST', payload=PAYLOAD,
                                            headers=headers, status=404)
                        self.assertEqual(result['error'], '文件不存在')

    def check_change(self, base: str, headers: dict[str, str], project: Path,
                     change: str, status: int, fragment: str) -> None:
        url = urlsplit(base)
        body = json.dumps(PAYLOAD).encode()
        fields = {**headers, 'Host': url.netloc, 'Origin': base, 'Content-Type': 'application/json',
                  'Content-Length': str(len(body)), 'Connection': 'close', 'Expect': '100-continue'}
        saved = project.with_name('original')
        with socket.create_connection((url.hostname, url.port), timeout=5) as sock:
            head = ''.join(f'{key}: {value}\r\n' for key, value in fields.items())
            sock.sendall(f'POST {OPEN} HTTP/1.1\r\n{head}\r\n'.encode())
            # Axum starts reading the JSON body after the workspace middleware.
            with sock.makefile('rb') as stream:
                self.assertEqual(stream.readline(), b'HTTP/1.1 100 Continue\r\n')
                self.assertEqual(stream.readline(), b'\r\n')
            project.rename(saved)
            try:
                if change == 'file':
                    project.write_text('ordinary file', encoding='utf-8')
                elif change == 'link':
                    project.symlink_to(saved, target_is_directory=True)
                sock.sendall(body)
                with HTTPResponse(sock) as response:
                    response.begin()
                    payload = json.loads(response.read())
                    self.assertEqual(response.status, status, payload)
                    self.assertIn(fragment, payload['error'])
                    self.assertNotIn(project.name, payload['error'])
            finally:
                if project.is_symlink() or project.is_file():
                    project.unlink()
                saved.rename(project)


if __name__ == '__main__':
    unittest.main()
