"""Agent / Chat 重试边界：空回复、仅思考、坏工具协议、历史不重复、副作用只一次。

本文件即测试口径（本地模型模拟，不涉及任何业务代码改动）：

1. 模型返回空回复（无 content、无 tool_calls，finish_reason=stop）→ 额外重试 1 次；
   第 2 次拿到正文即继续该轮。
2. 模型只返回思考（只有 reasoning_content，无 content、无 tool_calls）→ 同样额外重试 1 次。
3. 供应商侧工具协议损坏（tool_calls 的 arguments 不是合法 JSON）→ 额外重试 2 次
   （共 3 次请求），第 3 次正常即继续。
4. 重试必须复用同一批历史：重试请求的 messages 与失败那次完全一致；失败那次的
   assistant 结果既不落库，也不进入后续请求。
5. 重试不重放已执行的工具：一个批次里的工具只执行（产生副作用）一次；已提交的
   tool 结果会出现在该轮后续每次请求里，那只是历史回放，不是重跑。
6. 额外重试用尽后任务按失败结束，不会把空回复当成成功答案。
7. 业务参数错误（arguments 是合法 JSON，但业务取值非法）不进入新的重试：只按正常
   流程把失败结果交回模型，请求次数不额外增加。
8. attempt 每个模型轮从 1 重新计数（同一轮内的额外重试继续递增）：一轮两次请求是
   [1, 2]，两轮各两次是 [1, 2, 1, 2]；每次模型请求对应一个 api_request_start。

两个约定（实现时按此口径）：
a. 额外重试预算按“每次模型请求”重置，同一任务不同轮之间互不消耗对方额度；
b. 额外重试是即时重试，不进入网络重试的 10 秒退避（否则等待时间会叠到用例里）。

运行（注意 attempt 每轮重置，两轮各两次请求是 [1, 2, 1, 2]）：
    ASTRION_HEADLESS_BIN=backend-rust/target/debug/astrion-headless \
        /opt/homebrew/bin/python3.11 -B test/2026-11-29_对话重试边界/retry_http.py
"""
from __future__ import annotations

import json
import os
import sys
import tempfile
import threading
import time
from collections import defaultdict
from http.server import ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / '2026-11-27_RustAgent工具对照'))
from knowledge_media_http import (Browser, LocalServices, ROOT, fixture_environment,
                                  model_catalog_host, stored_document)

MODEL = 'retry-boundary-local'

# Agent 场景
A_EMPTY = 'Agent: retry one empty completion'
A_THINK = 'Agent: retry one thinking-only completion'
A_BAD_TOOL = 'Agent: retry two broken tool protocols'
A_EXHAUST_EMPTY = 'Agent: empty completion exhausts its retry'
A_EXHAUST_TOOL = 'Agent: broken tool protocol exhausts its retries'
A_SIDE_EFFECT = 'Agent: a tool runs once across retries'
A_BUSINESS = 'Agent: a business argument error is not retried'

# Chat 场景
C_EMPTY = 'Chat: retry one empty completion'
C_THINK = 'Chat: retry one thinking-only completion'
C_BAD_TOOL = 'Chat: retry two broken tool protocols'
C_EXHAUST_EMPTY = 'Chat: empty completion exhausts its retry'
C_EXHAUST_TOOL = 'Chat: broken tool protocol exhausts its retries'
C_SIDE_EFFECT = 'Chat: a tool runs once across retries'
C_BUSINESS = 'Chat: a business argument error is not retried'

# 子智能体场景
D_DELEGATE = 'Child: delegate a transient 429 retry'
D_CHILD = 'Child retry fixture task'
D_ANSWER = 'Child recovered after a transient 429'

ANSWER = 'Retry boundary recovered'
SIDE_ANSWER = 'Side effect executed once'
SIDE_LINE = 'retry-boundary-once'
SIDE_FILE = 'retry-boundary.txt'
SIDE_TOOL_ID = 'side-effect-call'
MEMORY_ENTRY = 'retry-boundary-once'
WAIT = 45  # 单个任务的上限，覆盖可能的退避等待


def chunk(delta, finish, **extra):
    event = json.dumps({**extra, 'choices': [{'index': 0, 'delta': delta, 'finish_reason': finish}]})
    return f'data: {event}\n\ndata: [DONE]\n\n'.encode()


def text(value):
    return chunk({'content': value}, 'stop')


def thinking_only(value='Weighing the retry boundary'):
    return chunk({'reasoning_content': value}, 'stop')


def nothing():
    """空回复：finish_reason=stop，但既没有 content 也没有 tool_calls。"""
    return chunk({}, 'stop')


def tool_call(name, identifier, arguments):
    return chunk({'tool_calls': [{'index': 0, 'id': identifier, 'type': 'function',
                                  'function': {'name': name, 'arguments': json.dumps(arguments)}}]},
                 'tool_calls')


def broken_tool(name, identifier):
    """坏工具协议：arguments 不是合法 JSON（截断的字节流），不是业务参数错误。"""
    return chunk({'tool_calls': [{'index': 0, 'id': identifier, 'type': 'function',
                                  'function': {'name': name, 'arguments': '{"retry_boundary":'}}]},
                 'tool_calls', usage={'prompt_tokens': 9, 'completion_tokens': 4, 'total_tokens': 13})


def script(*replies):
    """按第 count 次请求（从 1 开始）返回固定回复；超出部分重复最后一个。"""
    def respond(count, body):
        return replies[min(count, len(replies)) - 1]
    return respond


class Services(LocalServices):
    def write_json(self, status, body, retry_after=None):
        payload = json.dumps(body).encode()
        self.send_response(status)
        self.send_header('Content-Type', 'application/json')
        if retry_after is not None:
            self.send_header('Retry-After', str(retry_after))
        self.send_header('Content-Length', str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        messages = body['messages']
        inputs = [m['content'] for m in messages if m['role'] == 'user' and isinstance(m['content'], str)]
        if any(D_CHILD in value for value in inputs[:2]):
            prompt = D_CHILD
        else:
            prompt = next((value for value in reversed(inputs) if value in self.server.scenarios), '')
        if not prompt:
            self.server.errors.append(messages)
            return self.write(400, 'application/json', b'{"error":"unexpected synthetic request"}')
        self.server.requests[prompt].append(messages)
        count = len(self.server.requests[prompt])
        if prompt == D_CHILD and count == 1:
            # Transient 429 for the child, with a provider delay. The child uses
            # the same shared classifier/retry path as the main agent.
            return self.write_json(429, {'error': {
                'type': 'rate_limit', 'message': 'try later',
            }}, retry_after=1)
        return self.write(200, 'text/event-stream', self.server.scenarios[prompt](count, body))


def until(browser, url, done, timeout=WAIT):
    deadline = time.monotonic() + timeout
    row = None
    while time.monotonic() < deadline:
        row = browser.api('GET', url).get('data')
        if done(row):
            return row
        time.sleep(.05)
    raise AssertionError(row)


def attempts(row):
    return [event['data'].get('attempt') for event in row['events'] if event['type'] == 'api_request_start']


def check_attempts(row, rounds):
    """attempt 每个模型轮从 1 重置：rounds 是每轮的请求次数，(2, 2) → [1, 2, 1, 2]。"""
    expected = [number for length in rounds for number in range(1, length + 1)]
    seen = attempts(row)
    assert seen == expected, (seen, expected)


def messages_of(requests, role):
    return [message for messages in requests for message in messages if message['role'] == role]


def tool_results(requests, identifier):
    return [message for message in messages_of(requests, 'tool')
            if message.get('tool_call_id') == identifier]


def text_of(content):
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return ''.join(part.get('text', '') for part in content if isinstance(part, dict))
    if isinstance(content, dict):
        return content.get('text', '')
    return ''


def answers(document):
    """只取“纯回复”assistant：带 tool_calls 的那条是工具批次记录，不算答案。"""
    return [text_of(message.get('content')) or ''
            for message in document['messages']
            if message.get('role') == 'assistant' and not message.get('tool_calls')]


def run():
    binary = Path(os.environ.get(
        'ASTRION_HEADLESS_BIN', ROOT / 'backend-rust/target/debug/astrion-headless'
    )).resolve(strict=True)
    with tempfile.TemporaryDirectory() as td, ThreadingHTTPServer(('127.0.0.1', 0), Services) as service:
        # macOS can expose its temporary directory via /var and /private/var.
        # Register the workspace using the same canonical identity as the worker.
        tmp = Path(td).resolve()
        env = fixture_environment(tmp)
        env['ASTRION_RESOURCE_ROOT'] = str(ROOT)
        data = Path(env['DATA_DIR'])
        data.mkdir()
        # 关掉自动标题，否则标题请求会混进模型请求计数。
        (data / 'personalization.json').write_text(json.dumps({'auto_generate_title': False}))
        config = Path(env['DEPLOY_CONFIG_DIR']) / 'custom_models.json'
        config.write_text(json.dumps({'models': [{
            'model_name': MODEL, 'model_id': MODEL,
            'url': f'http://127.0.0.1:{service.server_port}/v1', 'apikey': 'fixture-only',
        }]}))
        service.scenarios = {
            D_DELEGATE: script(
                tool_call('create_sub_agent', 'delegate-child-429', {
                    'name': 'retry-child', 'summary': 'Check child retry', 'task': D_CHILD,
                    'working_dir': '.', 'intelligence': 'same', 'access_level': 'workspace_write',
                }),
                text('Parent delegated the retry task'),
            ),
            D_CHILD: script(text(D_ANSWER)),
            A_EMPTY: script(nothing(), text(ANSWER)),
            A_THINK: script(thinking_only(), text(ANSWER)),
            A_BAD_TOOL: script(broken_tool('run_command', 'broken-1'),
                               broken_tool('run_command', 'broken-2'), text(ANSWER)),
            A_EXHAUST_EMPTY: script(nothing()),
            A_EXHAUST_TOOL: script(broken_tool('run_command', 'broken-exhaust')),
            A_SIDE_EFFECT: script(
                nothing(),
                tool_call('run_command', SIDE_TOOL_ID,
                          {'command': f'printf "{SIDE_LINE}\\n" >> {SIDE_FILE}', 'timeout': 5}),
                nothing(),
                text(SIDE_ANSWER),
            ),
            A_BUSINESS: script(
                # arguments 是合法 JSON，只是业务取值非法（tasks 不是数组）。
                tool_call('todo_create', 'business-call', {'overview': 'Boundary', 'tasks': 'not-a-list'}),
                text(ANSWER),
            ),
            C_EMPTY: script(nothing(), text(ANSWER)),
            C_THINK: script(thinking_only(), text(ANSWER)),
            C_BAD_TOOL: script(broken_tool('update_memory', 'chat-broken-1'),
                               broken_tool('update_memory', 'chat-broken-2'), text(ANSWER)),
            C_EXHAUST_EMPTY: script(nothing()),
            C_EXHAUST_TOOL: script(broken_tool('update_memory', 'chat-broken-exhaust')),
            C_SIDE_EFFECT: script(
                nothing(),
                tool_call('update_memory', SIDE_TOOL_ID,
                          {'operation': 'append', 'content': MEMORY_ENTRY}),
                nothing(),
                text(SIDE_ANSWER),
            ),
            C_BUSINESS: script(
                # arguments 合法，operation 取值非法：业务参数错误，不得重试。
                tool_call('update_memory', 'chat-business', {'operation': 'bogus', 'content': 'x'}),
                text(ANSWER),
            ),
        }
        service.requests = defaultdict(list)
        service.errors = []
        worker = threading.Thread(target=service.serve_forever, daemon=True)
        worker.start()
        try:
            with model_catalog_host(binary, env, tmp / 'host.log') as listening:
                browser = Browser(listening)
                workspace = Path(env['HOST_PROJECT_PATH'])
                database = data / 'conversations/default/conversations.sqlite3'

                def start_agent(prompt, execution='sandbox'):
                    conversation = browser.api('POST', '/api/conversations?workspace_id=default', {
                        'settings': {'model_key': MODEL, 'work_mode': 'execute',
                                     'permission_mode': 'unrestricted', 'execution_mode': execution,
                                     'network_permission': 'restricted', 'run_mode': 'fast',
                                     'thinking_mode': False, 'reasoning_effort': None},
                    }, status=201)['conversation_id']
                    task = browser.api('POST', '/api/tasks?workspace_id=default', {
                        'message': prompt, 'model_key': MODEL, 'conversation_id': conversation,
                    }, status=202)
                    task_id = task.get('data', task)['task_id']
                    return conversation, f'/api/tasks/{task_id}?workspace_id=default&from=0'

                def finish_agent(prompt, rounds, status, groups=(), execution='sandbox'):
                    conversation, url = start_agent(prompt, execution)
                    row = until(browser, url, lambda value: value['status'] != 'running')
                    assert row['status'] == status, (prompt, row)
                    seen = service.requests[prompt]
                    assert len(seen) == sum(rounds), (prompt, len(seen), rounds)
                    check_attempts(row, rounds)
                    # 重试必须复用同一批历史：失败那次不得改写请求内容。
                    for group in groups:
                        first = seen[group[0]]
                        for index in group[1:]:
                            assert seen[index] == first, (prompt, index)
                    return conversation, row, seen

                # --- Agent -------------------------------------------------
                # 空回复：该轮额外 1 次（attempt [1,2]），历史不变，落库只有最终答案。
                conversation, row, seen = finish_agent(A_EMPTY, (2,), 'succeeded', groups=((0, 1),))
                assert answers(stored_document(database, conversation)) == [ANSWER], \
                    stored_document(database, conversation)['messages']

                # 仅思考：该轮额外 1 次（attempt [1,2]），落库不得留下只有思考的空 assistant。
                conversation, row, seen = finish_agent(A_THINK, (2,), 'succeeded', groups=((0, 1),))
                assert answers(stored_document(database, conversation)) == [ANSWER], \
                    stored_document(database, conversation)['messages']

                # 坏工具协议：该轮额外 2 次（attempt [1,2,3]），一个工具都没执行。
                conversation, row, seen = finish_agent(A_BAD_TOOL, (3,), 'succeeded', groups=((0, 1, 2),))
                assert not messages_of(seen, 'tool'), (A_BAD_TOOL, messages_of(seen, 'tool'))
                assert answers(stored_document(database, conversation)) == [ANSWER]
                assert stored_document(database, conversation)['token_statistics']['total_output_tokens'] == 8
                assert not (workspace / SIDE_FILE).exists()

                # 用尽：空回复该轮 2 次（attempt [1,2]）后失败，而不是把空回复当成功。
                finish_agent(A_EXHAUST_EMPTY, (2,), 'failed')
                # 用尽：坏协议该轮 3 次（attempt [1,2,3]）后失败。
                finish_agent(A_EXHAUST_TOOL, (3,), 'failed')

                # 副作用唯一 + 每轮预算独立：空→工具→空→正文，两轮各 2 次（[1,2,1,2]）。
                # 写文件需要真实执行（macOS 沙箱下写 workspace 会被拒），故用 direct。
                conversation, row, seen = finish_agent(A_SIDE_EFFECT, (2, 2), 'succeeded',
                                                       groups=((0, 1), (2, 3)), execution='direct')
                assert (workspace / SIDE_FILE).read_text() == f'{SIDE_LINE}\n', \
                    (workspace / SIDE_FILE).read_text()
                # 已提交的 tool 结果会在该轮后续每次请求里各出现一次（历史回放），
                # 但工具只执行一次，所以每个请求里都只有 1 条。
                assert not tool_results(seen[:2], SIDE_TOOL_ID), seen[:2]
                for index in (2, 3):
                    assert len(tool_results([seen[index]], SIDE_TOOL_ID)) == 1, (index, seen[index])
                assert answers(stored_document(database, conversation)) == [SIDE_ANSWER]

                # 业务参数错误不重试：两轮各 1 次请求，第 2 次只多一条失败工具结果。
                conversation, row, seen = finish_agent(A_BUSINESS, (1, 1), 'succeeded')
                results = json.loads(messages_of(seen[1:], 'tool')[0]['content'])
                assert results['success'] is False, results
                assert not messages_of(seen[:1], 'tool'), seen[:1]

                # 子智能体与主智能体共用同一套 HTTP 分类/重试：首个请求短暂 429，
                # 第二个请求恢复；子智能体必须复用同一批历史并落最终答案。
                delegated, row, _ = finish_agent(D_DELEGATE, (1, 1), 'succeeded')
                children_url = f'/api/sub_agents?workspace_id=default&conversation_id={delegated}'
                child, = until(browser, children_url,
                               lambda rows: rows and rows[0]['status'] != 'running')
                assert child['status'] == 'idle' and child['final_result'] == D_ANSWER, child
                child_requests = service.requests[D_CHILD]
                assert len(child_requests) == 2, child_requests
                assert child_requests[0] == child_requests[1], child_requests

                # --- Chat --------------------------------------------------
                def start_chat(prompt, operation):
                    chat = browser.api('POST', '/api/chat/tasks', {
                        'message': prompt, 'model_key': MODEL, 'operation_id': operation,
                    })['data']
                    return f"/api/chat/tasks/{chat['task_id']}"

                def finish_chat(prompt, operation, rounds, status, groups=()):
                    row = until(browser, start_chat(prompt, operation),
                                lambda value: value['status'] != 'running')
                    assert row['status'] == status, (prompt, row)
                    seen = service.requests[prompt]
                    assert len(seen) == sum(rounds), (prompt, len(seen), rounds)
                    check_attempts(row, rounds)
                    for group in groups:
                        first = seen[group[0]]
                        for index in group[1:]:
                            assert seen[index] == first, (prompt, index)
                    return row, seen

                row, seen = finish_chat(C_EMPTY, 'boundary-chat-empty', (2,), 'succeeded', groups=((0, 1),))
                assert answers(row['view']['document']) == [ANSWER], row['view']['document']

                row, seen = finish_chat(C_THINK, 'boundary-chat-think', (2,), 'succeeded', groups=((0, 1),))
                assert answers(row['view']['document']) == [ANSWER], row['view']['document']

                row, seen = finish_chat(C_BAD_TOOL, 'boundary-chat-broken', (3,), 'succeeded',
                                        groups=((0, 1, 2),))
                assert not messages_of(seen, 'tool'), messages_of(seen, 'tool')
                assert answers(row['view']['document']) == [ANSWER], row['view']['document']

                assert row['view']['document']['token_statistics']['total_output_tokens'] == 8

                finish_chat(C_EXHAUST_EMPTY, 'boundary-chat-empty-exhaust', (2,), 'failed')
                finish_chat(C_EXHAUST_TOOL, 'boundary-chat-broken-exhaust', (3,), 'failed')

                row, seen = finish_chat(C_SIDE_EFFECT, 'boundary-chat-side', (2, 2), 'succeeded',
                                        groups=((0, 1), (2, 3)))
                memory = json.loads((data / 'chat/memory/memories.json').read_text())
                assert memory['global'] == [MEMORY_ENTRY], memory
                # 每处请求都只带 1 条已提交的 tool 结果（历史回放，不是重跑）。
                assert not tool_results(seen[:2], SIDE_TOOL_ID), seen[:2]
                for index in (2, 3):
                    assert len(tool_results([seen[index]], SIDE_TOOL_ID)) == 1, (index, seen[index])
                assert answers(row['view']['document']) == [SIDE_ANSWER], row['view']['document']

                row, seen = finish_chat(C_BUSINESS, 'boundary-chat-business', (1, 1), 'succeeded')
                results = json.loads(messages_of(seen[1:], 'tool')[0]['content'])
                assert results['success'] is False, results
                # 业务参数错误不得改写记忆：仍然只有副作用用例写入的那一条。
                assert json.loads((data / 'chat/memory/memories.json').read_text())['global'] == [MEMORY_ENTRY]

                assert not service.errors, service.errors
        finally:
            service.shutdown()
            worker.join()
    print('Agent / Chat 空回复与仅思考额外 1 次、坏工具协议额外 2 次、'
          '重试复用同一批历史、工具只执行一次、用尽即失败、业务参数错误不重试：全部通过')


if __name__ == '__main__':
    run()
