"""Agent / Chat 摘要请求的重试边界：9 次额外重试、临时错误恢复、永久错误立即停止。

本文件只做黑盒验证，不修改业务代码：

* 摘要请求返回 HTTP 503 / 429 且带 ``Retry-After: 0`` 时属于临时错误，最多额外重试
  9 次（共 10 次请求）。本测试同时覆盖两个边界：
  - Agent：前 9 次 503，第 10 次成功，任务应继续正常完成；
  - Chat：连续 10 次 429，第 10 次后必须失败，不能再发起第 11 次请求。
* 摘要请求返回 HTTP 400 属于永久错误，必须只请求 1 次就失败，不得消耗重试预算。
* 临时错误恢复后，摘要应真正写入对话；永久错误/预算耗尽时不得写入摘要。
* Agent 已推送最终文本后手动排队压缩：摘要 400 只记录压缩失败，任务仍成功，
  text_end 与最终消息都恰好一次。
* 首次摘要返回空文本时按临时输出重试一次，第二次成功并写入摘要。

摘要请求的识别方式与生产请求一致：Agent 的压缩提示词包含「系统正在自动压缩」，
Chat 的摘要请求首条 system 消息以「请总结这段对话」开头。

运行（需先构建 astrion-headless）：

    ASTRION_HEADLESS_BIN=<repo>/backend-rust/target/debug/astrion-headless \\
        python3 test/2026-11-29_对话重试边界/compression_retry.py

Python 解释器需要安装 Pillow（本机为 /opt/homebrew/bin/python3.11）。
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

MODEL = 'compression-retry-local'
SUMMARY_PREFIX = '请总结这段对话'
AGENT_MARK = '系统正在自动压缩'
SUMMARY_TEXT = 'fixture compact summary'
NORMAL_TEXT = 'fixture normal answer'

# 每个用例使用独立种子，摘要请求和普通请求都携带完整历史，种子会出现在两者中。
AGENT_TRANSIENT = 'Agent compression transient seed 503'
AGENT_PERMANENT = 'Agent compression permanent seed 400'
AGENT_CLOSING = 'Agent compression closing final seed 400'
AGENT_EMPTY = 'Agent compression empty summary seed'
CHAT_TRANSIENT = 'Chat compression transient seed 429'
CHAT_PERMANENT = 'Chat compression permanent seed 400'
SEEDS = {
    AGENT_TRANSIENT: AGENT_TRANSIENT,
    AGENT_PERMANENT: AGENT_PERMANENT,
    AGENT_CLOSING: AGENT_CLOSING,
    AGENT_EMPTY: AGENT_EMPTY,
    CHAT_TRANSIENT: CHAT_TRANSIENT,
    CHAT_PERMANENT: CHAT_PERMANENT,
}

# failures：前多少次摘要请求返回错误；empty：随后多少次摘要请求返回空文本；
# status：错误状态码；hold_final：是否在普通终局回答流中暂停，等待手动排队压缩。
BEHAVIOR = {
    AGENT_TRANSIENT: {'failures': 9, 'status': 503},
    AGENT_PERMANENT: {'failures': 1, 'status': 400},
    AGENT_CLOSING: {'failures': 1, 'status': 400, 'hold_final': True},
    AGENT_EMPTY: {'failures': 0, 'empty': 1, 'status': 200},
    CHAT_TRANSIENT: {'failures': 10, 'status': 429},
    CHAT_PERMANENT: {'failures': 1, 'status': 400},
}

WAIT = 60  # 空摘要重试自带 10 秒退避
CHAT_FILLER = 'compression retry filler ' * 600  # 约 14k 字符，足以跨过 Chat 估算阈值


def content_parts(message: dict):
    content = message.get('content')
    if isinstance(content, str):
        return [content]
    if isinstance(content, list):
        return [part.get('text', '') for part in content
                if isinstance(part, dict) and isinstance(part.get('text'), str)]
    return []


def all_text(messages) -> str:
    return '\n'.join(text for message in messages for text in content_parts(message))


def is_summary(messages) -> bool:
    if not messages:
        return False
    first = messages[0]
    if (first.get('role') == 'system' and isinstance(first.get('content'), str)
            and first['content'].startswith(SUMMARY_PREFIX)):
        return True
    return AGENT_MARK in all_text(messages)


def case_of(messages):
    text = all_text(messages)
    return next((case for case, seed in SEEDS.items() if seed in text), None)


def delta(content: str) -> bytes:
    text = json.dumps({
        'choices': [{'index': 0, 'delta': {'content': content}, 'finish_reason': 'stop'}],
    })
    return f'data: {text}\n\n'.encode()


def response(content: str, usage=None) -> bytes:
    parts = [delta(content)]
    if usage is not None:
        parts.append(f'data: {json.dumps({"choices": [], "usage": usage})}\n\n'.encode())
    parts.append(b'data: [DONE]\n\n')
    return b''.join(parts)


class Services(LocalServices):
    def write_json(self, status: int, body: dict, *, retry_after: int | None = None):
        payload = json.dumps(body).encode()
        self.send_response(status)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(payload)))
        if retry_after is not None:
            self.send_header('Retry-After', str(retry_after))
        self.end_headers()
        self.wfile.write(payload)

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        messages = body.get('messages') or []
        case = case_of(messages)
        if case is None:
            self.server.errors.append(messages)
            return self.write_json(400, {'error': {'message': 'unexpected synthetic request'}})
        summary = is_summary(messages)
        if summary:
            count = self.server.summary_counts[case] + 1
            self.server.summary_counts[case] = count
            behavior = BEHAVIOR[case]
            if count <= behavior['failures']:
                return self.write_json(
                    behavior['status'],
                    {'error': {'message': 'fixture compression failure',
                               'type': ('rate_limit' if behavior['status'] == 429 else
                                        'server_error' if behavior['status'] >= 500 else 'invalid_request'),
                               'code': 'fixture_compression_failure'}},
                    retry_after=0,
                )
            if count <= behavior['failures'] + behavior.get('empty', 0):
                usage = {'prompt_tokens': 21, 'completion_tokens': 0}
                return self.write(200, 'text/event-stream', response('', usage))
            # 摘要会被写进压缩后的请求；把种子带在摘要里，后续普通请求仍可识别用例。
            usage = {'prompt_tokens': 21, 'completion_tokens': 7}
            return self.write(200, 'text/event-stream', response(f'{SUMMARY_TEXT} {case}', usage))

        count = self.server.normal_counts[case] + 1
        self.server.normal_counts[case] = count
        if BEHAVIOR[case].get('hold_final') and count == 1:
            return self.hold_final()
        # 首个 Agent 请求把上下文用量抬高，下一轮才会触发自动压缩。Chat 不依赖用量。
        usage = {'prompt_tokens': 5000, 'completion_tokens': 9, 'current_context_tokens': 5000}
        return self.write(200, 'text/event-stream', response(NORMAL_TEXT, usage))

    def hold_final(self):
        """先送出最终文本，不结束流；测试在此期间手动排队压缩。"""
        self.send_response(200)
        self.send_header('Content-Type', 'text/event-stream')
        self.end_headers()
        self.wfile.write(delta(NORMAL_TEXT))
        self.wfile.flush()
        self.server.final_started.set()
        assert self.server.final_release.wait(WAIT), 'final response was never released'
        self.wfile.write(b'data: [DONE]\n\n')
        self.wfile.flush()


def until(browser, url, done, timeout=WAIT):
    deadline = time.monotonic() + timeout
    row = None
    while time.monotonic() < deadline:
        row = browser.api('GET', url).get('data')
        if done(row):
            return row
        time.sleep(.05)
    raise AssertionError(row)


def start_agent(browser, prompt):
    conversation = browser.api('POST', '/api/conversations?workspace_id=default', {
        'settings': {'model_key': MODEL, 'work_mode': 'execute',
                     'permission_mode': 'unrestricted', 'execution_mode': 'sandbox',
                     'network_permission': 'restricted', 'run_mode': 'fast',
                     'thinking_mode': False, 'reasoning_effort': None},
    }, status=201)['conversation_id']
    task = browser.api('POST', '/api/tasks?workspace_id=default', {
        'message': prompt, 'model_key': MODEL, 'conversation_id': conversation,
    }, status=202)
    task_id = task.get('data', task)['task_id']
    return conversation, f'/api/tasks/{task_id}?workspace_id=default&from=0'


def wait_task(browser, url):
    return until(browser, url, lambda row: row['status'] != 'running')


def start_chat(browser, prompt, operation, conversation=None, parent=None):
    body = {'message': prompt, 'model_key': MODEL, 'operation_id': operation}
    if conversation is not None:
        body['conversation_id'] = conversation
    if parent is not None:
        body['parent_id'] = parent
    chat = browser.api('POST', '/api/chat/tasks', body)['data']
    return chat['conversation_id'], f"/api/chat/tasks/{chat['task_id']}"


def latest_leaf(row):
    return row['view']['document']['metadata']['chat']['latest_leaf_id']


def run():
    binary = Path(os.environ.get(
        'ASTRION_HEADLESS_BIN', ROOT / 'backend-rust/target/debug/astrion-headless'
    )).resolve(strict=True)
    with tempfile.TemporaryDirectory() as td, ThreadingHTTPServer(('127.0.0.1', 0), Services) as service:
        tmp = Path(td)
        env = fixture_environment(tmp)
        env['ASTRION_RESOURCE_ROOT'] = str(ROOT)
        data = Path(env['DATA_DIR'])
        data.mkdir()
        (data / 'personalization.json').write_text(json.dumps({
            'auto_generate_title': False,
            'auto_deep_compress_enabled': True,
            'deep_compress_trigger_tokens': 1000,
            'chat_deep_compress_trigger_tokens': 7000,
        }))
        config = Path(env['DEPLOY_CONFIG_DIR']) / 'custom_models.json'
        config.write_text(json.dumps({'models': [{
            'model_name': MODEL, 'model_id': MODEL,
            'url': f'http://127.0.0.1:{service.server_port}/v1', 'apikey': 'fixture-only',
        }]}))
        service.summary_counts = defaultdict(int)
        service.normal_counts = defaultdict(int)
        service.errors = []
        service.final_started = threading.Event()
        service.final_release = threading.Event()
        worker = threading.Thread(target=service.serve_forever, daemon=True)
        worker.start()
        try:
            with model_catalog_host(binary, env, tmp / 'host.log') as listening:
                browser = Browser(listening)
                agent_database = data / 'conversations/default/conversations.sqlite3'
                chat_database = data / 'chat/conversations/conversations.sqlite3'

                # Agent：9 次临时错误后第 10 次成功，任务继续完成。
                conversation, url = start_agent(browser, AGENT_TRANSIENT)
                first = wait_task(browser, url)
                assert first['status'] == 'succeeded', first
                browser.api('POST', '/api/conversation/compress-limit', {
                    'conversation_id': conversation, 'tokens': 1000,
                })
                task = browser.api('POST', '/api/tasks?workspace_id=default', {
                    'message': 'continue after transient compression failure',
                    'model_key': MODEL, 'conversation_id': conversation,
                }, status=202)
                url = f"/api/tasks/{task.get('data', task)['task_id']}?workspace_id=default&from=0"
                finished = wait_task(browser, url)
                assert finished['status'] == 'succeeded', finished
                assert service.summary_counts[AGENT_TRANSIENT] == 10, service.summary_counts
                # 首次普通请求 + 压缩后的普通请求。
                assert service.normal_counts[AGENT_TRANSIENT] == 2, service.normal_counts
                document = stored_document(agent_database, conversation)
                records = document['metadata']['deep_compression_records']
                assert records and SUMMARY_TEXT in records[-1]['summary'], records

                # Agent：永久错误只请求一次，任务失败，不写摘要。
                conversation, url = start_agent(browser, AGENT_PERMANENT)
                wait_task(browser, url)
                browser.api('POST', '/api/conversation/compress-limit', {
                    'conversation_id': conversation, 'tokens': 1000,
                })
                task = browser.api('POST', '/api/tasks?workspace_id=default', {
                    'message': 'continue after permanent compression failure',
                    'model_key': MODEL, 'conversation_id': conversation,
                }, status=202)
                url = f"/api/tasks/{task.get('data', task)['task_id']}?workspace_id=default&from=0"
                finished = wait_task(browser, url)
                assert finished['status'] == 'failed', finished
                assert 'HTTP 400' in (finished.get('error') or ''), finished
                assert service.summary_counts[AGENT_PERMANENT] == 1, service.summary_counts
                assert service.normal_counts[AGENT_PERMANENT] == 1, service.normal_counts
                assert not stored_document(agent_database, conversation)['metadata']['deep_compression_records']

                # Agent：最终文本已开始后手动排队压缩；摘要 400 只让压缩失败，终局回答仍成功且只出现一次。
                conversation, url = start_agent(browser, AGENT_CLOSING)
                try:
                    assert service.final_started.wait(WAIT), 'Agent final text never started'
                    started = until(browser, url, lambda row: any(
                        event['type'] == 'text_start' for event in row.get('events', [])))
                    assert started['status'] == 'running', started
                    queued = browser.api(
                        'POST', f'/api/conversations/{conversation}/compress', status=202)
                    assert queued['data']['queued'] is True, queued
                finally:
                    service.final_release.set()
                finished = wait_task(browser, url)
                assert finished['status'] == 'succeeded', finished
                assert service.summary_counts[AGENT_CLOSING] == 1, service.summary_counts
                assert service.normal_counts[AGENT_CLOSING] == 1, service.normal_counts
                document = stored_document(agent_database, conversation)
                answers = [message for message in document['messages']
                           if all_text([message]).strip() == NORMAL_TEXT]
                assert len(answers) == 1, answers
                text_ends = [event for event in finished['events']
                             if event['type'] == 'text_end'
                             and event['data'].get('full_content') == NORMAL_TEXT]
                assert len(text_ends) == 1, text_ends
                assert not document['metadata']['deep_compression_records'], document['metadata']
                assert 'HTTP 400' in (document['metadata']['compression_error'] or ''), document['metadata']
                failures = [event for event in finished['events']
                            if event['type'] == 'compression_state'
                            and 'error' in event['data']]
                assert failures and 'HTTP 400' in failures[-1]['data']['error'], finished

                # Agent：空摘要被当作临时输出重试一次，随后成功并写入摘要。
                conversation, url = start_agent(browser, AGENT_EMPTY)
                first = wait_task(browser, url)
                assert first['status'] == 'succeeded', first
                browser.api('POST', '/api/conversation/compress-limit', {
                    'conversation_id': conversation, 'tokens': 1000,
                })
                task = browser.api('POST', '/api/tasks?workspace_id=default', {
                    'message': 'continue after empty compression summary',
                    'model_key': MODEL, 'conversation_id': conversation,
                }, status=202)
                url = f"/api/tasks/{task.get('data', task)['task_id']}?workspace_id=default&from=0"
                finished = wait_task(browser, url)
                assert finished['status'] == 'succeeded', finished
                assert service.summary_counts[AGENT_EMPTY] == 2, service.summary_counts
                assert service.normal_counts[AGENT_EMPTY] == 2, service.normal_counts
                records = stored_document(agent_database, conversation)['metadata']['deep_compression_records']
                assert records and SUMMARY_TEXT in records[-1]['summary'], records

                # Chat：连续 10 次 429，预算耗尽后失败；不得出现第 11 次摘要请求。
                conversation, url = start_chat(browser, CHAT_TRANSIENT, 'compression-retry-chat-seed')
                seed = wait_task(browser, url)
                browser.api('POST', f'/api/chat/conversations/{conversation}/compress-limit',
                            {'tokens': 7000})
                _, url = start_chat(browser, CHAT_FILLER, 'compression-retry-chat-transient',
                                    conversation, latest_leaf(seed))
                finished = wait_task(browser, url)
                assert finished['status'] == 'failed', finished
                assert 'HTTP 429' in (finished.get('error') or ''), finished
                assert service.summary_counts[CHAT_TRANSIENT] == 10, service.summary_counts
                assert service.normal_counts[CHAT_TRANSIENT] == 1, service.normal_counts
                chat_document = stored_document(chat_database, conversation)
                assert chat_document['metadata']['chat']['summaries'] == [], chat_document

                # Chat：永久错误只请求一次，任务失败，不写摘要。
                conversation, url = start_chat(browser, CHAT_PERMANENT, 'compression-retry-chat-permanent-seed')
                seed = wait_task(browser, url)
                browser.api('POST', f'/api/chat/conversations/{conversation}/compress-limit',
                            {'tokens': 7000})
                _, url = start_chat(browser, CHAT_FILLER, 'compression-retry-chat-permanent',
                                    conversation, latest_leaf(seed))
                finished = wait_task(browser, url)
                assert finished['status'] == 'failed', finished
                assert 'HTTP 400' in (finished.get('error') or ''), finished
                assert service.summary_counts[CHAT_PERMANENT] == 1, service.summary_counts
                assert service.normal_counts[CHAT_PERMANENT] == 1, service.normal_counts
                chat_document = stored_document(chat_database, conversation)
                assert chat_document['metadata']['chat']['summaries'] == [], chat_document

                assert not service.errors, service.errors
        finally:
            service.shutdown()
            worker.join()
    print('Agent/Chat 摘要重试边界、终局压缩失败隔离、空摘要恢复：全部通过')


if __name__ == '__main__':
    run()
