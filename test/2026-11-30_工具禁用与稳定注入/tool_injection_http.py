"""Verify tool category changes on requests sent by a real Host Agent."""
from __future__ import annotations

import json
import os
import sys
import tempfile
import threading
from http.server import ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / '2026-11-27_RustAgent设置生效'))
from settings_http import (
    Browser, CATALOG, DISABLED, LocalServices, ROOT, STATUS, URL_SUFFIX, call,
    create, fixture_environment, model_catalog_host, preferences, schemas, wait_for_task,
)

TOGGLE = 'Toggle categories during the model request.'
REENABLE = 'Try the restored tools.'
OMIT = 'Try calling an omitted tool.'
AFTER_COMPRESSION = 'Continue after the summary.'
MCP_ALIAS = 'mcp__fixture__echo'
MCP_ADDED = 'mcp__fixture__new_echo'
FILENAME = 'fixture.txt'
CATEGORIES = ('read_focus', 'terminal_command', 'terminal_realtime', 'communication')
DISABLED_RESULT = 'ERROR\nerror_code: tool_disabled\nerror: 用户禁用了这个工具'


class Services(LocalServices):
    def do_POST(self):
        if self.path != '/mcp':
            return super().do_POST()
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        method = body['method']
        if method == 'notifications/initialized':
            self.write(202, 'application/json', b'')
            return
        if method == 'initialize':
            result = {'protocolVersion': '2025-03-26', 'capabilities': {'tools': {}},
                      'serverInfo': {'name': 'fixture', 'version': '1'}}
        elif method == 'tools/list':
            names = ['echo', 'new_echo'] if self.server.mcp_refreshed else ['echo']
            result = {'tools': [{'name': name, 'inputSchema': {'type': 'object'}} for name in names]}
        elif method == 'tools/call' and body['params']['name'] == 'echo':
            result = {'content': [{'type': 'text', 'text': 'Local MCP response'}]}
        else:
            self.server.errors.append(f'Unexpected MCP method: {method}')
            self.write(400, 'application/json', b'{}')
            return
        self.write(200, 'application/json', json.dumps({
            'jsonrpc': '2.0', 'id': body['id'], 'result': result,
        }).encode())

    def calls(self, body):
        self.server.captures.append(body)
        message = user_messages(body)[-1]
        if '系统正在自动压缩' in message:
            return 'Synthetic summary of the tool category fixture.'
        receipts = tool_results(body)
        if message == TOGGLE and 'disable-read' not in receipts:
            self.server.arrived.set()
            assert self.server.resume.wait(8), 'Timed out waiting for category settings'
            return [
                call('read_file', 'disable-read', {'path': FILENAME}),
                call('call_loaded_tool', 'disable-command', {'tool_name':'run_command', 'arguments':{'command':'echo fixture > unexpected.txt'}}),
                call('sleep', 'disable-sleep', {'seconds': 0.01}),
                call(STATUS, 'disable-stub', {}),
                call('ask_user', 'disable-question', {'question': 'Fixture prompt'}),
                call('todo_create', 'allowed-todo', {
                    'overview': 'Tool injection fixture', 'tasks': [{'title': 'Check tools'}],
                }),
                call('call_loaded_tool', 'allowed-mcp', {'tool_name':MCP_ALIAS, 'arguments':{}}),
            ]
        if message == REENABLE and 'enabled-read' not in receipts:
            return [call('read_file', 'enabled-read', {'path': FILENAME}),
                    call('sleep', 'enabled-sleep', {'seconds': 0.01})]
        if message == OMIT and 'omitted-read' not in receipts:
            self.server.arrived.set()
            assert self.server.resume.wait(8), 'Timed out waiting for MCP discovery refresh'
            return [call('read_file', 'omitted-read', {'path': FILENAME}),
                    call(MCP_ALIAS, 'omission-mcp', {})]
        return 'Model fixture completed'


def user_messages(body: dict) -> list:
    return [message['content'] for message in body['messages'] if message['role'] == 'user']


def tool_results(body: dict) -> dict:
    # Model requests carry the text projection, not the stored JSON receipts.
    return {message['tool_call_id']: message['content']
            for message in body['messages'] if message['role'] == 'tool'}


def verify_prefix(first: dict, followup: dict) -> None:
    prefix = first['messages']
    assert followup['messages'][:len(prefix)] == prefix
    assert user_messages(first) == user_messages(followup)


def toggle_categories(browser: Browser, cid: str, categories: tuple, enabled: bool) -> set:
    names = set()
    for category in categories:
        payload = browser.api('POST', f'/api/tool-settings{URL_SUFFIX}&conversation_id={cid}', {
            'category': category, 'enabled': enabled,
        })
        row = next(row for row in payload['categories'] if row['id'] == category)
        assert payload['success'] and row['enabled'] is enabled, row
        names.update(row['tools'])
    return names


def start(browser: Browser, cid: str, message: str) -> dict:
    return browser.api('POST', '/api/tasks' + URL_SUFFIX, {
        'message': message, 'conversation_id': cid, 'model_key': 'chat-local',
    }, status=202)


def verify(browser: Browser, service: ThreadingHTTPServer, workspace: Path) -> None:
    config = browser.api('GET', '/api/personalization' + URL_SUFFIX)['data']
    assert config['omit_disabled_tools'] is False and 'silent_tool_disable' not in config
    assert browser.api('POST', '/api/mcp/servers', {
        'id': 'fixture', 'transport': 'streamable_http', 'url': service.origin + '/mcp',
    })['success']
    assert browser.api('PUT', '/api/mcp/access/main', {'server_ids': ['fixture']})['success']
    assert browser.api('POST', '/api/mcp/sync', {'id': 'fixture'})['success']
    cid = create(browser, permission_mode='unrestricted')

    task = start(browser, cid, TOGGLE)
    try:
        assert service.arrived.wait(6), service.errors
        toggle_categories(browser, cid, CATEGORIES, False)
    finally:
        service.resume.set()
    assert wait_for_task(browser, task) == cid
    before, after = service.captures
    verify_prefix(before, after)
    frozen = before['messages'][0]['content']
    assert f'{STATUS}：已被设置禁用' in frozen.split(DISABLED, 1)[1]
    assert 'read_file：已被设置禁用' not in frozen
    assert STATUS in frozen.split(CATALOG, 1)[1].strip().split('\n\n', 1)[0]
    assert STATUS not in schemas(before)
    assert {'load_tools', 'call_loaded_tool', 'read_file', 'run_command', 'sleep', 'ask_user', MCP_ALIAS} <= schemas(before).keys()
    assert json.dumps(after['tools']) == json.dumps(before['tools'])
    assert user_messages(after) == [TOGGLE]
    results = tool_results(after)
    denied = ['disable-read', 'disable-command', 'disable-sleep', 'disable-stub', 'disable-question']
    assert list(results) == [*denied, 'allowed-todo', 'allowed-mcp'], results
    for name in denied:
        assert results[name] == DISABLED_RESULT, results[name]
    assert results['allowed-todo'].startswith('OK\n') and results['allowed-mcp'].startswith('OK\n'), results
    assert not (workspace / 'unexpected.txt').exists()

    toggle_categories(browser, cid, CATEGORIES, True)
    assert wait_for_task(browser, start(browser, cid, REENABLE)) == cid
    restored, restored_followup = service.captures[2:]
    verify_prefix(restored, restored_followup)
    assert restored['messages'][0]['content'] == frozen
    assert json.dumps(restored['tools']) == json.dumps(restored_followup['tools']) == json.dumps(before['tools'])
    results = tool_results(restored_followup)
    assert results['enabled-read'].startswith('OK\n') and results['enabled-read'].endswith('\nSynthetic test text'), results['enabled-read']
    assert results['enabled-sleep'].splitlines()[0] == 'OK', results['enabled-sleep']
    assert user_messages(restored_followup) == [TOGGLE, REENABLE]

    assert 'list_remote_workspaces' in schemas(before)
    names_to_omit = toggle_categories(browser, cid, (*CATEGORIES, 'sub_agent', 'easter_egg', 'remote_workspace'), False)
    preferences(browser, {'omit_disabled_tools': True})
    service.arrived.clear()
    service.resume.clear()
    task = start(browser, cid, OMIT)
    try:
        assert service.arrived.wait(6), service.errors
        service.mcp_refreshed = True
        assert browser.api('POST', '/api/mcp/sync', {'id': 'fixture'})['success']
    finally:
        service.resume.set()
    assert wait_for_task(browser, task) == cid
    omitted, refreshed = service.captures[4:]
    verify_prefix(omitted, refreshed)
    assert omitted['messages'][0]['content'] == frozen
    assert user_messages(refreshed) == [TOGGLE, REENABLE, OMIT]
    expected = [tool for tool in before['tools']
                if tool['function']['name'] not in names_to_omit | {'load_tools','call_loaded_tool'}]
    assert omitted['tools'] == expected, schemas(omitted).keys()
    assert MCP_ADDED in schemas(refreshed)
    assert [tool for tool in refreshed['tools'] if tool['function']['name'] != MCP_ADDED] == expected
    results = tool_results(refreshed)
    assert results['omitted-read'] == DISABLED_RESULT and results['omission-mcp'].startswith('OK\n'), results

    compression = browser.api('POST', f'/api/conversations/{cid}/compress' + URL_SUFFIX, status=202)
    assert wait_for_task(browser, compression) == cid
    assert wait_for_task(browser, start(browser, cid, AFTER_COMPRESSION)) == cid
    summary, rebuilt = service.captures[6:]
    assert summary['messages'][0]['content'] == frozen
    rebuilt_prompt = rebuilt['messages'][0]['content']
    assert 'read_file：已被设置禁用' in rebuilt_prompt.split(DISABLED, 1)[1]
    assert CATALOG not in rebuilt_prompt
    assert rebuilt['tools'] == refreshed['tools']
    assert not service.errors, service.errors


def run() -> None:
    binary = Path(os.environ.get('ASTRION_HEADLESS_BIN',
                                 ROOT / 'backend-rust/target/debug/astrion-headless')).resolve(strict=True)
    with tempfile.TemporaryDirectory(dir=HERE) as temporary, ThreadingHTTPServer(('127.0.0.1', 0), Services) as service:
        root = Path(temporary).resolve()
        env = fixture_environment(root)
        env['ASTRION_RESOURCE_ROOT'] = str(ROOT)
        data = Path(env['DATA_DIR'])
        data.mkdir()
        (data / 'personalization.json').write_text(json.dumps({
            'auto_generate_title': False, 'skill_hints_enabled': False,
            'silent_tool_disable': True, 'disabled_tool_categories': ['sub_agent'],
            'tool_loading_enabled': True, 'tool_loading_deferred': [STATUS],
        }))
        workspace = Path(env['HOST_PROJECT_PATH'])
        (workspace / FILENAME).write_text('Synthetic test text', encoding='utf-8')
        service.origin = f'http://127.0.0.1:{service.server_port}'
        service.captures, service.errors = [], []
        service.arrived, service.resume = threading.Event(), threading.Event()
        service.mcp_refreshed = False
        (Path(env['DEPLOY_CONFIG_DIR']) / 'custom_models.json').write_text(json.dumps({'models': [{
            'model_name': 'chat-local', 'model_id': 'chat-local',
            'url': service.origin + '/v1', 'apikey': 'fixture-only',
        }]}))
        worker = threading.Thread(target=service.serve_forever, daemon=True)
        worker.start()
        try:
            with model_catalog_host(binary, env, root / 'host.log') as listening:
                verify(Browser(listening), service, workspace)
        finally:
            service.shutdown()
            worker.join()
    print('Stable tool injection, mixed batches, omission, live MCP refresh and compression passed.')


if __name__ == '__main__':
    run()
