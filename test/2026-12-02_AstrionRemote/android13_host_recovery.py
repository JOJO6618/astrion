#!/usr/bin/env python3
"""Open a persisted Host reply twice through the delivered APK and Android Chrome.

The shared Host fixture observes the disconnected task from a separate direct
client. Android drives a fresh system Chrome profile through the real Relay
and Host forms. On first entry it selects the conversation from history. After
an App force-stop it opens the same device and waits for the original reply.
"""
from __future__ import annotations

import argparse
import hashlib
import http.client
import json
import os
import secrets
import subprocess
import tempfile
import time
from contextlib import ExitStack
from functools import partial
from pathlib import Path
from urllib.parse import urlsplit

import android_emulator_smoke as emulator
import android_tls_browser as tls_browser
import mobile_web_e2e as web

PAGE_DRIVER = Path(__file__).with_name('android_host_page.mjs')
FINAL_HEADLESS = web.ROOT / (
    'desktop-electron/dist-rust/mac-arm64/Astrion.app/Contents/Resources/runtime/rust/astrion-headless'
)


def phase_requests(proxy: web.TlsProxy, start: int) -> list[dict]:
    """Report ordered paths and statuses, excluding cookies and request bodies."""
    return [
        {"index": index, **{key: row.get(key) for key in ('host', 'method', 'path', 'status', 'authenticated')}}
        for index, row in enumerate(proxy.requests()[start:], start)
        if tls_browser._is_chrome_record(row)
    ]


def verify_route(rows: list[dict], fixture: dict, page: dict) -> list[dict]:
    relay = urlsplit(fixture['relay_origin']).netloc
    device = urlsplit(fixture['device_origin']).netloc
    steps = []
    if page['relay_login']:
        steps.append((relay, 'POST', '/api/account/password'))
    steps.extend([
        (relay, 'POST', f"/api/devices/{fixture['device_id']}/open"),
        (device, 'POST', '/.astrion/claim'),
    ])
    if page['host_login']:
        steps.append((device, 'POST', '/host-login'))
    steps.append((device, 'GET', f"/api/conversations/{fixture['conversation_id']}/bootstrap"))
    evidence = []
    remaining = iter(rows)
    tab_responses = iter(page['tab_route'])
    for host, method, path in steps:
        tab_row = next((item for item in tab_responses if (item['host'], item['method'], item['path'])
                        == (host, method, path)), None)
        if tab_row is None or tab_row['status'] != 200:
            raise emulator.Failure(f'{method} {path} was not successful in this tab: {tab_row}')
        row = next((item for item in remaining if item['host'] == host and
                    item['path'] == path and item['method'] == method), None)
        if row is None or row['status'] != 200:
            raise emulator.Failure(f'{method} {path} did not succeed in this visit: {row}')
        if (path.endswith('/open') or path.endswith('/bootstrap')) and not row['authenticated']:
            raise emulator.Failure(f'{method} {path} had no session header')
        evidence.append(row)
    return evidence


def finish_phone_task(
    host: web.Client, model: web.FixtureModelServer, task_id: str, conversation_id: str,
) -> dict:
    """Release the Android-submitted turn after the App PID is gone, before Connect."""
    assert model.task_arrived.wait(20), 'Model never received the Android message'

    def status() -> dict:
        task = host.request('GET', f'/api/tasks/{task_id}?workspace_id=default').json()['data']
        assert task['task_id'] == task_id and task['conversation_id'] == conversation_id
        return task

    before = status()['status']
    assert before == 'running', f'Expected Android task to be running after the force-stop, got {before}'
    released = time.time()
    model.phone_disconnected.set()

    def terminal() -> dict | None:
        task = status()
        return task if task['status'] in ('succeeded', 'cancelled', 'failed') else None

    saved = web.wait_for('disconnected Android turn', terminal, timeout=40)
    assert saved['status'] == 'succeeded' and not model.disconnect_wait_expired.is_set()
    assert float(saved['updated_at']) >= released
    path = f'/api/conversations/{conversation_id}/messages?workspace_id=default'
    messages = host.request('GET', path).json()['data']['messages']
    for role, expected in (('user', model.held_message), ('assistant', model.reply)):
        assert sum(m.get('role') == role and m.get('content') == expected for m in messages) == 1
    web.step(f'Direct Host observed Android-submitted task {task_id}: {before} -> succeeded, '
             'assistant reply persisted before the new phone connection')
    return {'task_id': task_id, 'after_force_stop': before, 'status': saved['status'],
            'released_at': released, 'saved_at': saved['updated_at'], 'observed_at': time.time()}


def open_other_conversation(host: web.Client, model: web.FixtureModelServer, fixture: dict) -> str:
    """Leave a different, newer nonempty conversation selected on the computer."""
    scope = '?workspace_id=default'
    message = 'Desktop-only turn ' + secrets.token_hex(8)
    model.hold_reply(message, 'Reply to the desktop-only turn')
    model.phone_disconnected.set()
    token = host.request('GET', '/api/csrf-token').json()['token']
    headers = {'X-CSRF-Token': token}
    accepted = host.request('POST', '/api/tasks' + scope, {
        'first_submission_id': secrets.token_hex(16), 'message': message,
        'conversation_settings': {
            'model_key': fixture['model_key'], 'work_mode': 'execute', 'run_mode': 'fast',
            'thinking_mode': False, 'reasoning_effort': None, 'permission_mode': 'readonly',
            'execution_mode': 'sandbox', 'network_permission': 'restricted',
        },
    }, headers=headers, expected=(202,)).json()['data']
    other = accepted['conversation_id']
    assert other != fixture['conversation_id']

    def completed() -> str | None:
        task = host.request('GET', f"/api/tasks/{accepted['task_id']}{scope}").json()['data']
        assert task['conversation_id'] == other
        return task['status'] if task['status'] in ('succeeded', 'failed', 'cancelled') else None

    assert web.wait_for('separate desktop turn', completed, timeout=40) == 'succeeded'
    host.request('PUT', f'/api/conversations/{other}/load' + scope, {}, headers=headers)
    current = host.request('GET', '/api/conversations/current' + scope).json()['data']
    listing = host.request('GET', '/api/conversations' + scope + '&non_empty=1&limit=2').json()['data']
    assert current['id'] == other
    assert [row['id'] for row in listing['conversations']] == [other, fixture['conversation_id']]
    web.step(f'Direct Host selected {other} as its newest nonempty conversation before phone reconnect')
    return other


def phone_acceptance(
    args: argparse.Namespace, proxy: web.TlsProxy, fixture: dict,
    host: web.Client, model: web.FixtureModelServer,
) -> None:
    args.relay_url = fixture['relay_origin']
    args.writable_system = True
    smoke = emulator.SmokeTest(args)
    debug_port = 0
    browser_package = ''
    visit_start = len(proxy.requests())
    result = {key: fixture[key] for key in ('device_id', 'task_id', 'conversation_id')}
    result['image'] = args.image
    followup = {}
    if args.submit_from_phone:
        followup = {
            'followup_message': 'Sent from Android Chrome ' + secrets.token_hex(8),
            'followup_reply': 'Completed on the Host while Android was disconnected ' + secrets.token_hex(8),
        }
        model.hold_reply(followup['followup_message'], followup['followup_reply'], timeout=150)

    def while_stopped(phone: emulator.SmokeTest, label: str) -> None:
        if label != 'after-relay' or not followup:
            return
        assert not phone.pidof() and result['initial']['tab_closed']
        stopped_at = time.time()
        turn = finish_phone_task(host, model, result['initial']['submitted_task'], fixture['conversation_id'])
        assert not phone.pidof(), 'App restarted before the computer persisted the reply'
        result['offline_turn'] = {**turn, 'app_stopped_at': stopped_at, 'app_absent_after_save': True}

    def prepare(phone: emulator.SmokeTest) -> None:
        nonlocal browser_package, debug_port
        assert (phone.evidence_data['ro.build.version.release'], phone.evidence_data['ro.build.version.sdk']) == ('13', '33')
        tls_browser.install_system_ca(phone, proxy.authority)
        tls_browser.set_reverse(phone, proxy.port)
        browser_package = tls_browser.ensure_browser(phone)
        tls_browser.prepare_chrome_first_run(phone, browser_package)
        # tcp:0 reserves an ephemeral port atomically on this isolated adb server.
        assigned = phone.adb('-s', phone.serial, 'forward', 'tcp:0',
                             'localabstract:chrome_devtools_remote').stdout.strip()
        debug_port = int(assigned)

    def visit(phone: emulator.SmokeTest, url: str, *, phase: str) -> None:
        nonlocal visit_start
        existing_tabs = []
        if phase == 'reopen':
            edit, connect, _ = phone.wait_form(30)
            for address in (edit['text'].strip(), phone.pref_origin()):
                if not emulator.same_origin(address, url):
                    raise emulator.Failure('App did not restore the previous Relay address')
            connection = http.client.HTTPConnection('127.0.0.1', debug_port, timeout=5)
            try:
                connection.request('GET', '/json/list')
                response = connection.getresponse()
                assert response.status == 200
                existing_tabs = [item['id'] for item in json.load(response) if item['type'] == 'page']
            finally:
                connection.close()
            assert result['initial']['tab_id'] not in existing_tabs, 'Original tab survived closure'
            if args.competing_conversation:
                result['host_selected_before_reconnect'] = open_other_conversation(host, model, fixture)
            visit_start = len(proxy.requests())
            result['reconnect_at'] = time.time()
            if followup:
                turn = result['offline_turn']
                assert turn['app_stopped_at'] <= turn['released_at'] <= float(turn['saved_at']) <= turn['observed_at'] <= result['reconnect_at']
            phone.tap(connect)
        tls_browser._wait_chrome_focus(phone, browser_package)
        tls_browser.wait_for_saved_origin(phone, url, 20)
        first_me = tls_browser._first_chrome_me(proxy, visit_start)
        if phase == 'initial' and first_me['status'] != 401:
            raise emulator.Failure('Fresh system browser already had an authenticated session')
        if first_me['status'] not in (200, 401):
            raise emulator.Failure(f"Unexpected Relay account status {first_me['status']}")
        browser_input = {key: fixture[key] for key in (
            'relay_origin', 'relay_account', 'relay_password', 'host_password', 'device_id',
            'device_name', 'device_origin', 'workspace_id', 'conversation_id', 'message', 'reply',
        )}
        browser_input['existing_tabs'] = existing_tabs
        completed = subprocess.run(
            ['node', str(PAGE_DRIVER)], cwd=web.ROOT, text=True,
            input=json.dumps({**browser_input, **followup, 'phase': phase, 'port': debug_port}),
            stdout=subprocess.PIPE,
            timeout=min(args.browser_timeout, max(1, smoke.deadline - time.monotonic())),
        )
        page = json.loads(completed.stdout)
        result[phase] = page
        page['relay_first_me'] = first_me['status']
        page['window_start_index'] = visit_start
        page['chrome_pid'] = tls_browser._pidof(phone, browser_package)
        if completed.returncode or not page.get('ok'):
            raise emulator.Failure(f"{phase} Android Chrome failed at {page.get('stage')}: {page.get('error')}")
        if phase == 'reopen':
            assert page['tab_id'] != result['initial']['tab_id']
            assert page['chrome_pid'] and page['chrome_pid'] == result['initial']['chrome_pid']
        if page['relay_login'] != (first_me['status'] == 401):
            raise emulator.Failure('Observed Relay form disagrees with this visit’s authentication result')
        if phase == 'initial' and not page['host_login']:
            raise emulator.Failure('Fresh browser did not require the configured Host password')
        if not page['visible'] or page['reply'] != fixture['reply']:
            raise emulator.Failure(f'{phase} did not display the exact assistant reply')
        rows = phase_requests(proxy, visit_start)
        page['route'] = verify_route(rows, fixture, page)
        if followup:
            submissions = [r for r in rows if r['host'] == urlsplit(fixture['device_origin']).netloc
                           and r['method'] == 'POST' and r['path'] == '/api/tasks']
            if phase == 'initial':
                assert len(submissions) == 1 and submissions[0]['status'] == 202
                assert submissions[0]['authenticated'] and page['submitted_task'] != fixture['task_id']
                page['submission'] = submissions[0]
            else:
                assert not submissions, 'App resubmitted the message on reconnect'
                assert page['followup_reply'] == followup['followup_reply']
        print(f"[android-web] {phase}: {page['selection']}, exact assistant reply visible, "
              f"bootstrap {page['route'][-1]['status']}", flush=True)
        if phase == 'initial' and not page.get('tab_closed'):
            raise emulator.Failure('Original Custom Tab was not closed before the force-stop')

    smoke.add_hook('after_boot', prepare)
    smoke.add_hook('after_relay', partial(visit, phase='initial'))
    smoke.add_hook('while_app_stopped', while_stopped)
    smoke.add_hook('after_relay_restart', partial(visit, phase='reopen'))
    passed = False
    try:
        smoke.run_all()
        restart = smoke.evidence_data['restart_after-relay']
        if restart['pid_before'] == restart['pid_restarted']:
            raise emulator.Failure('App PID was reused after the force-stop')
        passed = True
    finally:
        model.phone_disconnected.set()
        result['restart'] = smoke.evidence_data.get('restart_after-relay')
        for key in ('apk', 'apk_size', 'apk_sha256', 'install', 'package_path', 'ro.build.version.release', 'ro.build.version.sdk'):
            result[key] = smoke.evidence_data.get(key)
        if not passed:
            result['last_requests'] = phase_requests(proxy, visit_start)[-32:]
        errors = smoke.cleanup()  # Shutting down this adb server also closes its private forwards.
        result['cleanup_errors'] = errors
        result['emulator_exit_code'] = smoke.proc.returncode if smoke.proc else None
        result['avd_removed'] = not smoke.avd_dir.exists() and not smoke.avd_ini.exists()
        result['result'] = 'PASS' if passed and not errors else 'FAIL'
        output = json.dumps(result, ensure_ascii=False, sort_keys=True)
        for key in ('host_password', 'relay_password', 'relay_account'):
            output = output.replace(fixture[key], '<redacted>')
        output = tls_browser.TOKEN_RE.sub('<redacted>', output)
        print('ANDROID13-RESULT ' + output, flush=True)
        if args.keep:
            record = Path(fixture['e2e_root']) / 'process-logs/android13-host-recovery.json'
            record.write_text(output + '\n', encoding='utf-8')
        if errors:
            raise emulator.Failure('Temporary emulator cleanup failed: ' + ', '.join(errors))


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--apk', type=Path, default=emulator.DEFAULT_APK)
    parser.add_argument('--sdk-root', type=Path, default=emulator.default_sdk())
    parser.add_argument('--java-home', type=Path, default=emulator.default_java())
    parser.add_argument('--image', default='system-images;android-33;google_apis;arm64-v8a')
    parser.add_argument('--image-dir', type=Path)
    parser.add_argument('--relay-bin', type=Path)
    parser.add_argument('--headless-bin', type=Path, default=FINAL_HEADLESS if FINAL_HEADLESS.is_file() else None)
    parser.add_argument('--gpu', default='swiftshader_indirect')
    parser.add_argument('--timeout', type=int, default=1800)
    parser.add_argument('--boot-timeout', type=int, default=600)
    parser.add_argument('--relay-timeout', type=int, default=90)
    parser.add_argument('--browser-timeout', type=int, default=1800)
    parser.add_argument('--submit-from-phone', action='store_true',
                        help='also send a new turn through the Android UI and complete it while disconnected')
    parser.add_argument('--competing-conversation', action='store_true',
                        help='select a newer completed conversation on the computer before Android reconnects')
    parser.add_argument('--keep', action='store_true', help='retain isolated Host fixture and evidence')
    parser.add_argument('--preflight', action='store_true', help='validate dependencies without starting a device')
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    for path, variable in ((args.headless_bin, 'ASTRION_HEADLESS_BIN'), (args.relay_bin, 'ASTRION_RELAY_BIN')):
        if path:
            selected = path.expanduser().resolve(strict=True)
            if not selected.is_file() or not os.access(selected, os.X_OK):
                raise emulator.Failure(f'Cannot execute the requested binary {selected}')
            os.environ[variable] = str(selected)
            with selected.open('rb') as stream:
                print(f'[package] {selected.name} sha256={hashlib.file_digest(stream, "sha256").hexdigest()}', flush=True)
    if args.headless_bin and any(part.endswith('.app') for part in args.headless_bin.parts):
        (args.headless_bin.parent / 'static/index.html').resolve(strict=True)
    if args.preflight:
        image = args.image_dir or Path(args.image.replace(';', '/'))
        for path in (args.apk, args.sdk_root / image, args.sdk_root / 'platform-tools/adb',
                     args.sdk_root / 'emulator/emulator', args.java_home / 'bin/java', PAGE_DRIVER,
                     web.locate_binary('ASTRION_HEADLESS_BIN', 'astrion-headless'),
                     web.locate_binary('ASTRION_RELAY_BIN', 'astrion-relay')):
            path.stat()
            print(f'[preflight] {path}')
        subprocess.run(['node', '-e', "require('playwright')"], cwd=web.ROOT, check=True)
        return 0
    nonce = secrets.token_hex(8)
    web.MESSAGE += f' android13-user-{nonce}'
    web.MODEL_REPLY += f' android13-reply-{nonce}'
    with ExitStack() as resources:
        if args.keep:
            root = Path(tempfile.mkdtemp(prefix='astrion-android13-host-recovery-'))
            print(f'[android-web] retaining isolated fixture {root}', flush=True)
        else:
            root = Path(resources.enter_context(tempfile.TemporaryDirectory(prefix='astrion-android13-host-recovery-')))
        web.run_acceptance(root, browser_observer=partial(phone_acceptance, args))
    if not args.keep:
        print('[cleanup] Isolated Host, Relay data and fixture CA removed', flush=True)
    print('ANDROID 13 EXTRA ACCEPTANCE PASSED', flush=True)
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
