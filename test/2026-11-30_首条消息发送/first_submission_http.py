"""Exercise concurrent first sends, lost responses and process restart on a private Web host."""
import json
import os
from concurrent.futures import ThreadPoolExecutor
from http.server import ThreadingHTTPServer
from pathlib import Path
import sqlite3
import sys
import tempfile
import threading
from uuid import uuid4

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / '2026-11-26_RustChat交接'))
from handoff_http import Browser, Provider, ROOT, dump, fixture_environment, request, rust, wait


class Model(Provider):
    def do_POST(self):
        self.rfile.read(int(self.headers['Content-Length']))
        self.server.calls.append(self.path)
        self.answer('accepted once')


def main():
    binary = Path(os.environ.get('ASTRION_HEADLESS_BIN', ROOT / 'backend-rust/target/debug/astrion-headless')).resolve(strict=True)
    with tempfile.TemporaryDirectory() as temp, ThreadingHTTPServer(('127.0.0.1', 0), Model) as model:
        directory = Path(temp).resolve()
        env = fixture_environment(directory)
        env['ASTRION_RESOURCE_ROOT'] = str(ROOT)
        data = Path(env['DATA_DIR'])
        endpoint = f'http://127.0.0.1:{model.server_port}/v1'
        dump(Path(env['DEPLOY_CONFIG_DIR']) / 'custom_models.json', {'models': [
            {'model_name': 'process-fixture', 'model_id': 'process-fixture', 'url': endpoint, 'apikey': 'fixture-only'}
        ]})
        dump(data / 'personalization.json', {'auto_generate_title': False, 'versioning_enabled_by_default': True,
                                            'versioning_backup_mode': 'shallow'})
        body = {'first_submission_id': str(uuid4()), 'message': 'same input', 'message_source': 'user',
                'conversation_settings': {'model_key': 'process-fixture', 'run_mode': 'fast', 'thinking_mode': False,
                                          'reasoning_effort': None, 'work_mode': 'execute', 'permission_mode': 'approval',
                                          'execution_mode': 'sandbox', 'network_permission': 'restricted'}}
        model.calls = []
        threading.Thread(target=model.serve_forever, daemon=True).start()
        try:
            for run in (1, 2):
                with rust(env, binary, endpoint + '/chat/completions', directory / f'web-{run}.log', web=True) as url:
                    browser = Browser(url, data)
                    def post(payload, status=202):
                        raw, _ = request(url, 'POST', '/api/tasks?workspace_id=default', status=status,
                                         headers={**browser.auth, 'Content-Type': 'application/json'},
                                         body=json.dumps(payload).encode())
                        return json.loads(raw)
                    if run == 1:
                        with ThreadPoolExecutor(2) as pool:
                            replies = [r['data'] for r in pool.map(post, (body, body))]
                        assert sum(r.get('replayed', False) for r in replies) == 1, replies
                        cid, tid = replies[0]['conversation_id'], replies[0]['task_id']
                        assert all((r['conversation_id'], r['task_id']) == (cid, tid) for r in replies)
                        wait('completed task', lambda: browser.api('GET', f'/api/tasks/{tid}?workspace_id=default')['status'] == 'succeeded')
                    retry = post(body)['data']
                    assert (retry['conversation_id'], retry['task_id'], retry['replayed']) == (cid, tid, True)
                    assert not post({**body, 'message': 'different input'}, 409)['success']
            with sqlite3.connect(data / 'conversations/default/conversations.sqlite3') as db:
                assert db.execute('SELECT COUNT(*) FROM conversations').fetchone()[0] == 1
                assert db.execute("SELECT COUNT(*) FROM messages WHERE role='user' AND json_extract(body,'$.content')=?", ('same input',)).fetchone()[0] == 1
            assert len(model.calls) == 1, model.calls
            initial = json.loads((data / 'save' / cid / 'snapshots/0.json').read_text())
            assert initial['rust_message_revision']['count'] == 0
        finally:
            model.shutdown()


if __name__ == '__main__':
    main()
