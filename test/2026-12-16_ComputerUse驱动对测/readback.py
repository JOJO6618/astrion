"""Apply the same explicit observe -> action -> observe sequence to each adapter."""
import json
import os
import time
from typing import Any, Dict

from actions import reference, system_focused, trusted
from contracts import verify
from observe import inspect, millis, state
from transport import BUNDLE, FIXTURE, MCP, Channel, text


def trial(f: Channel, m: MCP, action: str) -> Dict[str, Any]:
    target = state(f, 'reset')
    if system_focused(target) or not target['empty'] or target['count']:
        raise RuntimeError('target not reset or no longer in background')
    time.sleep(.12)
    start = time.monotonic()
    snapshot = inspect(m, target, 'tree')
    token = reference(m.kind, snapshot, 'Increment' if action == 'click' else 'ProbeText')
    if token is None:
        raise RuntimeError('missing or ambiguous reference')
    if m.kind == 'cua':
        args = dict(element_token=token, post_action_wait='none')
        if action != 'set_value':
            args['delivery_mode'] = 'background'
    else:
        args = dict(app=BUNDLE)
        if action == 'type_text':
            args['key_method'] = 'sky_key'
        else:
            args['element_index'] = token
        if action == 'click':
            args['click_method'] = 'accessibility'
    if action != 'click':
        args['value' if action == 'set_value' else 'text'] = '星河 Astrion 42'
    latest = state(f)
    if latest['pid'] != target['pid'] or latest['window'] != target['window'] or system_focused(latest):
        raise RuntimeError('target changed')
    sent = time.monotonic()
    result = m.call(action, args)
    latency = millis(sent)
    after = inspect(m, target, 'tree')
    round_trip = millis(start)
    time.sleep(.22)
    check = state(f)
    return {'action': action, 'action_ms': latency, 'round_trip_ms': round_trip,
            'receipt_images': sum(x.get('type') == 'image' for x in result.get('content', [])),
            'receipt_chars': len(text(result)), 'driver_error': bool(result.get('isError')),
            'error': text(result)[:160] if result.get('isError') else '',
            'read_back': not after.get('isError') and reference(m.kind, after, 'Increment') is not None,
            'verified': check['count'] == 1 if action == 'click' else check['textMatches'],
            'system_focus_change': system_focused(check), 'target': check}


def run() -> Dict[str, Any]:
    if not trusted():
        raise RuntimeError('Missing macOS accessibility authorization')
    os.environ['OPEN_COMPUTER_USE_ACTION_READ_BACK'] = '0'
    drivers = {}
    for kind in ('cua', 'ocu'):
        verify(kind)
        with Channel([str(FIXTURE)]) as fixture, MCP(kind) as m:
            fixture.receive()
            m.discover()
            time.sleep(.4)
            rows = []
            for action in ['click', 'set_value'] * 5 + ['type_text'] * 3:
                row = trial(fixture, m, action)
                rows.append(row)
                if row['system_focus_change'] or not row['verified'] or row['driver_error']:
                    break
            drivers[kind] = rows
    return {'time': time.strftime('%F %T %z'), 'drivers': drivers}


if __name__ == '__main__':
    print(json.dumps(run(), ensure_ascii=False, indent=2))
