"""macOS Host integration with a synthetic model and loopback desktop bridge."""
from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
import threading
import time
from http.server import ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / '2026-11-27_RustAgent设置生效'))
from settings_http import Browser, LocalServices, ROOT, call, create, fixture_environment, send


class Services(LocalServices):
    def do_POST(self):
        if not self.path.startswith('/browser/'):
            return super().do_POST()
        request = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        if self.path == '/browser/call':
            self.server.operations.append(request)
        reply = {'success': True, 'enabled': False, 'site': 'fixture.invalid'}
        if request.get('op') == 'tabs':
            reply['tabs'] = [{'id': 't1', 'title': 'Fixture tab'}]
        self.write(200, 'application/json', json.dumps(reply).encode())

    def calls(self, body):
        self.server.captures.append(body)
        index = len(self.server.captures)
        if index == 1:
            return [call('read_skill', 'manual', {'skill_name': 'browser-use', 'intent': '读取手册'})]
        if index in (2, 4, 6):
            calls = [call('browser_use', f'tabs-{index}', {
                'intent': '列出标签', 'action': 'tabs', 'arguments': {'action': 'list'},
            })]
            if index == 4:
                calls.insert(0, call('browser_use', 'bad', {
                    'intent': '检查参数', 'action': 'click', 'arguments': {'target': 'e1'},
                }))
            return calls
        return 'Done'


def verify(server, browser):
    cid = create(browser, permission_mode='readonly')
    send(browser, cid, 'disabled')
    for enabled in (True, False):
        reply = browser.api('POST', '/api/browser-tools?workspace_id=default', {
            'conversation_id': cid, 'enabled': enabled,
        })
        assert reply['success'] and reply['enabled'] == enabled, reply
        send(browser, cid, f'now {enabled}')
    assert not server.errors, server.errors
    assert len(server.captures) == 7, len(server.captures)
    definitions = []
    for body in server.captures:
        tools = [t['function'] for t in body['tools'] if t['function']['name'].startswith('browser_')]
        assert len(tools) == 1 and tools[0]['name'] == 'browser_use', tools
        assert len(tools[0]['parameters']['properties']['action']['enum']) == 24
        definitions.append(tools[0])
        assert body['messages'][0] == server.captures[0]['messages'][0]
    assert all(item == definitions[0] for item in definitions)
    messages = server.captures[-1]['messages']
    results = {m['tool_call_id']: m['content'] for m in messages if m['role'] == 'tool'}
    assert 'fill_saved_login' in results['manual'], results['manual'][:300]
    assert 'browser_disabled' in results['tabs-2'] and 'browser_disabled' in results['tabs-6'], results.keys()
    assert 'invalid_arguments' in results['bad'] and 'Fixture tab' in results['tabs-4']
    assert [op['op'] for op in server.operations] == ['tabs']
    assert server.operations[0]['args'] == {'action': 'list'}
    calls = [c['function'] for m in messages for c in m.get('tool_calls', []) if c['id'].startswith('tabs-')]
    assert len(calls) == 3 and all(c['name'] == 'browser_use' for c in calls)
    changes = [m['content'] for m in messages if m['role'] == 'user' and '【浏览器】' in m['content']]
    assert len(changes) == 2 and '开启' in changes[0] and '关闭' in changes[1], changes
    print('7 requests, one stable browser_use, real skill, mixed batch, replay, off/on/off passed')


def main():
    binary = ROOT / 'backend-rust/target/debug/astrion-headless'
    with tempfile.TemporaryDirectory(dir=HERE) as folder, ThreadingHTTPServer(('127.0.0.1', 0), Services) as server:
        root = Path(folder)
        env = fixture_environment(root)
        server.captures, server.operations, server.errors = [], [], []
        env.update(ASTRION_DESKTOP_VERSION='fixture', ASTRION_DESKTOP_STOP_STDIN='1',
                   ASTRION_RESOURCE_ROOT=str(ROOT), ASTRION_DESKTOP_BROWSER_TOKEN_FD='3',
                   ASTRION_DESKTOP_BRIDGE_PORT=str(server.server_port))
        data = Path(env['DATA_DIR'])
        data.mkdir()
        (data / 'personalization.json').write_text(json.dumps({
            'auto_generate_title': False, 'omit_disabled_tools': True, 'browser_tools_default': False,
        }))
        (root / 'config/custom_models.json').write_text(json.dumps({'models': [{
            'model_name': 'chat-local', 'model_id': 'chat-local', 'apikey': 'synthetic',
            'url': f'http://127.0.0.1:{server.server_port}/v1',
        }]}))
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        # Give only the test process descriptor 3, using the desktop bootstrap protocol.
        bootstrap = ('import os,sys; r,w=os.pipe(); os.write(w,b"a"*64+b"\\n"); os.close(w); '
                     'os.dup2(r,3); os.set_inheritable(3,True); os.execv(sys.argv[1],sys.argv[1:])')
        log = root / 'host.log'
        with log.open('w') as output:
            proc = subprocess.Popen([sys.executable, '-B', '-c', bootstrap, str(binary), '--port', '0',
                                     '--workspace', env['HOST_PROJECT_PATH'], '--data-dir', str(data),
                                     '--web', '--static-root', str(ROOT / 'static')], env=env,
                                    stdin=subprocess.PIPE, stdout=output, stderr=subprocess.STDOUT)
            try:
                for _ in range(400):
                    content = log.read_text()
                    assert proc.poll() is None, content[-1200:]
                    match = re.search(r'Astrion Rust server listening on (127\.0\.0\.1:\d+)', content)
                    if match:
                        verify(server, Browser('http://' + match[1]))
                        break
                    time.sleep(.025)
                else:
                    raise AssertionError(log.read_text()[-1200:])
            finally:
                proc.stdin.close()
                proc.wait(timeout=15)
                server.shutdown()
                worker.join()


if __name__ == '__main__':
    main()
