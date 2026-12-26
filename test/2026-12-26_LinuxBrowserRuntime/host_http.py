"""Isolated Linux only. Run with a disposable /run, HOME, credentials and profile.
Pass the Host and vault binaries. Refuses to touch an existing vault socket.
"""
import contextlib
import json
import os
from pathlib import Path
import re
import secrets
import socket
import subprocess
import sys
import tempfile
import threading
from http.server import ThreadingHTTPServer

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / '2026-11-27_RustAgent设置生效'))
sys.path.insert(0, str(HERE.parent / '2026-11-26_RustChat媒体'))
# The common HTTP fixture creates an unused PNG at import time. Do not
# require a system Pillow installation for this text-only HTTP test.
from unittest.mock import patch
import media_roundtrip
with patch.object(media_roundtrip, 'png_image', return_value=b''):
    from settings_http import Browser, LocalServices, ROOT, call, create, fixture_environment, model_catalog_host, send


@contextlib.contextmanager
def vault(root: Path, binary: str):
    state = root / 'vault'
    state.mkdir(mode=0o700, exist_ok=True)
    credentials = root / 'credentials'
    if not credentials.exists():
        credentials.mkdir(mode=0o700)
        (credentials / 'vault-key').write_bytes(secrets.token_bytes(32))
    folder = Path('/run') / f'astrion-browser-{os.getuid()}'
    folder.mkdir(mode=0o700)
    endpoint = folder / 'vault.sock'
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(endpoint))
        listener.listen()
        # Pass the listening socket in the same format as systemd Accept=no.
        start = ('import os,sys;os.dup2(int(sys.argv[1]),3);os.set_inheritable(3,True);'
                 'os.environ["LISTEN_PID"]=str(os.getpid());os.execv(sys.argv[2],sys.argv[2:])')
        proc = subprocess.Popen([sys.executable, '-IB', '-c', start, str(listener.fileno()), binary],
                                pass_fds=(listener.fileno(),), env={'STATE_DIRECTORY':str(state),
                                'CREDENTIALS_DIRECTORY':str(credentials), 'LISTEN_FDS':'1'})
        try:
            yield proc
        finally:
            proc.terminate()
            proc.wait(timeout=5)
            endpoint.unlink()
            folder.rmdir()


class Model(LocalServices):
    def do_GET(self):
        if self.path == '/signup':
            html = ('<form onsubmit="event.preventDefault()"><input autocomplete=username value=signup>'
                    '<input type=password autocomplete=current-password value="' + self.server.secret + '">'
                    '<button>SaveFixture</button></form>')
            return self.write(200, 'text/html', html.encode())
        if self.path == '/cross':
            return self.write(200, 'text/html', b'<form action="http://127.0.0.1:1/"><input type=password aria-label=Secret></form>')
        if self.path != '/login':
            return self.write(404, 'text/plain', b'missing')
        self.write(200, 'text/html', b'''<form onsubmit="event.preventDefault();fetch('/verify',{method:'POST',body:new URLSearchParams(new FormData(this))})">
          <input name=user autocomplete=username aria-label=Account>
          <input type=password name=pass autocomplete=current-password aria-label=Secret>
          <button>Submit</button></form>''')

    def do_POST(self):
        if self.path == '/verify':
            body = self.rfile.read(int(self.headers['Content-Length']))
            self.server.valid = body == ('user=fixture&pass=' + self.server.secret).encode()
            return self.write(200, 'text/plain', b'accepted')
        return super().do_POST()

    def calls(self, body):
        assert self.server.secret not in json.dumps(body), 'Secret leaked into model request'
        assert any(t['function']['name'] == 'browser_use' for t in body['tools'])
        replies = {m['tool_call_id']:str(m['content']) for m in body['messages'] if m['role']=='tool'}
        self.server.replies = replies
        def tool(action, args):
            return [call('browser_use', action, {'action':action,'arguments':args,'intent':'隔离夹具回归'})]
        if 'navigate' not in replies:
            return tool('navigate', {'url':self.server.destination})
        if 'snapshot' not in replies:
            return tool('snapshot', {})
        def ref(label):
            match = re.search(label + r'[^\n]*?ref=(e\d+)', replies['snapshot'])
            assert match, 'Expected form fields in snapshot'
            return match[1]
        if self.server.destination.startswith('file:'):
            assert 'ScriptReady' in replies['snapshot'], 'Local script did not run'
            assert 'OutsideRoot' not in replies['snapshot'], 'Loaded unauthorized resource'
            return 'ok'
        if self.server.destination.endswith('/signup'):
            if 'click' not in replies:
                return tool('click', {'element':'SaveFixture','target':ref('SaveFixture')})
            return 'ok'
        if 'fill_saved_login' not in replies:
            return tool('fill_saved_login', {'password_target':ref('Secret')})
        if self.server.destination.endswith('/cross') or self.server.read_only:
            return 'finished'
        if 'click' not in replies:
            return tool('click', {'element':'Submit','target':ref('Submit')})
        if 'network_requests' not in replies:
            return tool('network_requests', {})
        return 'ok'


def main():
    assert os.getuid() != 0
    with tempfile.TemporaryDirectory() as tmp, ThreadingHTTPServer(('127.0.0.1',0),Model) as server:
        root = Path(tmp)
        env = fixture_environment(root)
        env.update(ASTRION_RESOURCE_ROOT=str(ROOT), PATH=os.environ['PATH'])
        server.origin = f'http://127.0.0.1:{server.server_port}'
        server.secret, server.errors, server.replies, server.valid = secrets.token_hex(20), [], {}, False
        (root / 'config/custom_models.json').write_text(json.dumps({'models':[{'model_name':'chat-local',
            'model_id':'chat-local','apikey':'fixture','url':server.origin+'/v1'}]}))
        data = Path(env['DATA_DIR'])
        data.mkdir()
        (data/'personalization.json').write_text(json.dumps({'auto_generate_title':False,'browser_tools_default':True}))
        threading.Thread(target=server.serve_forever,daemon=True).start()
        try:
            with model_catalog_host(Path(sys.argv[1]),env,root/'host.log') as address:
                client = Browser(address)
                path = '/api/browser-vault'
                assert client.api('GET','/api/browser-tools')['supported']
                with vault(root, sys.argv[2]):
                    info = client.api('GET',path)
                    assert info['available'] and info['vaultAvailable'] and not info['records'], 'vault startup'
                    assert client.api('POST',path,{'action':'save','origin':server.origin,'username':'fixture','password':server.secret})['success']
                    client.api('POST',path,{'action':'fill','origin':server.origin},status=400)
                with vault(root,sys.argv[2]):
                    info = client.api('GET',path)
                    assert len(info['records']) == 1 and server.secret not in str(info)
                    assert server.secret.encode() not in (root/'vault/vault.sqlite3').read_bytes()
                    print('PASS vault encrypted, restart unlocked, public fill forbidden')
                    for route, mode, code in [('/login','readonly','readonly_denied'),('/cross','unrestricted','unsafe_login')]:
                        server.destination = server.origin + route
                        server.read_only = mode == 'readonly'
                        scoped = create(client,permission_mode=mode)
                        client.api('POST','/api/browser-tools?workspace_id=default',{'conversation_id':scoped,'enabled':True})
                        send(client,scoped,'Test that this isolated form refuses a disallowed saved login.')
                        assert not server.errors and code in server.replies['fill_saved_login'], code
                        assert not server.valid
                        client.api('POST','/api/browser-tools?workspace_id=default',{'conversation_id':scoped,'enabled':False})
                        print('PASS',code)
                    cid = create(client,permission_mode='unrestricted')
                    assert client.api('POST','/api/browser-tools?workspace_id=default',{'conversation_id':cid,'enabled':True})['success']
                    server.destination = server.origin + '/login'
                    send(client,cid,'Use the saved login on the isolated test website and submit it.')
                    print('Model calls:', list(server.replies), 'fixture errors:', server.errors)
                    assert server.valid and not server.errors and 'network_requests' in server.replies
                    print('PASS Host HTTP -> model -> browser -> vault -> login, no secret in model requests')
                    server.destination = server.origin + '/signup'
                    signup = create(client,permission_mode='unrestricted')
                    client.api('POST','/api/browser-tools?workspace_id=default',{'conversation_id':signup,'enabled':True})
                    send(client,signup,'Submit the synthetic form in the isolated fixture.')
                    assert not server.errors, server.errors
                    assert 'click' in server.replies and 'browser_unavailable' not in server.replies['click']
                    prompt = client.api('GET',path+'?workspace_id=default&conversation_id='+signup)['prompt']
                    assert prompt and prompt['username']=='signup' and 'password' not in prompt, 'Missing save prompt'
                    assert client.api('GET',path+'?workspace_id=default&conversation_id='+cid)['prompt'] is None
                    assert client.api('POST',path,{'action':'accept','conversation_id':signup,'id':prompt['id']})['success']
                    assert len(client.api('GET',path)['records']) == 2
                    print('PASS save prompt ownership, confirmation and shared records')
                    workspace = Path(env['HOST_PROJECT_PATH'])
                    (root/'private.js').write_text('document.body.textContent="OutsideRoot";')
                    (workspace/'ok.js').write_text('document.body.textContent="ScriptReady";')
                    page = workspace/'local.html'
                    page.write_text('<body>loading<script src="ok.js"></script><script src="../private.js"></script>')
                    server.destination = page.as_uri()
                    local = create(client,permission_mode='unrestricted')
                    client.api('POST','/api/browser-tools?workspace_id=default',{'conversation_id':local,'enabled':True})
                    send(client,local,'Inspect the authorized local fixture.')
                    assert not server.errors, server.errors
                    assert 'ScriptReady' in server.replies.get('snapshot','')
                    print('PASS file:// authorized relative script and blocked parent resource')
                    for conversation in [cid, signup, local]:
                        assert client.api('POST','/api/browser-tools?workspace_id=default',{'conversation_id':conversation,'enabled':False})['success']
        finally:
            server.shutdown()


if __name__ == '__main__':
    main()
