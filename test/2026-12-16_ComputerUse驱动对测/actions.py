"""Use semantic actions only, tied to a fresh reference on the named fixture."""
import ctypes
import json
import re
import time
from typing import Any, Dict, Optional

from contracts import verify
from observe import inspect, millis, state, stats
from transport import BUNDLE, FIXTURE, MCP, Channel, text

Result = Dict[str, Any]


def trusted() -> bool:
    api = ctypes.CDLL('/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices')
    api.AXIsProcessTrusted.restype = ctypes.c_bool
    return bool(api.AXIsProcessTrusted())


def reference(kind: str, result: Result, label: str) -> Optional[str]:
    if result.get('isError'):
        return None
    if kind == 'cua':
        detail = result.get('structuredContent') or {}
        if detail.get('degraded'):
            return None
        found = [e['element_token'] for e in detail.get('elements', [])
                 if e.get('element_token') and label in (e.get('label'), e.get('name'), e.get('title'))]
    else:
        found = []
        for row in text(result).splitlines():
            if label in row and any(role in row.lower() for role in ('button', 'textfield', 'checkbox', 'text field')):
                match = re.search(r'^\s*(?:[-*]\s*)?(?:\[|<)?(\d+)(?:\]|:|>|\s)', row)
                if match:
                    found.append(match[1])
    return found[0] if len(found) == 1 else None


def system_focused(target: Result) -> bool:
    # Some drivers set NSApp.isActive locally without making this the front process.
    return any(target[k] for k in ('isFront', 'key', 'keyEvents', 'frontSamples', 'workspaceActivations'))


def test_case(m: MCP, fixture: Channel, case: str) -> Result:
    before = state(fixture, 'reset')
    if system_focused(before):
        return {'case': case, 'status': 'skipped: foreground'}
    time.sleep(.1)
    label = {'text': 'ProbeText', 'toggle': 'Flag'}.get(case, 'Increment')
    snapshot = inspect(m, before, 'tree')
    token = reference(m.kind, snapshot, label)
    if not token:
        return {'case': case, 'status': 'no unique reference', 'error': bool(snapshot.get('isError'))}
    if case in ('rename', 'disable'):
        state(fixture, case)
        time.sleep(.15)
    guard = state(fixture)
    if guard['pid'] != before['pid'] or guard['window'] != before['window'] or system_focused(guard):
        raise RuntimeError('fixture changed or acquired focus')
    action = 'set_value' if case == 'text' else 'click'
    if m.kind == 'cua':
        args = {'element_token': token}
        if case != 'default_wait':
            args['post_action_wait'] = 'none'
        if action == 'click':
            args['delivery_mode'] = 'background'
    else:
        args = {'app': BUNDLE, 'element_index': token}
        if action == 'click':
            args['click_method'] = 'accessibility'
    if action == 'set_value':
        args['value'] = '星河 Astrion 42'
    start = time.monotonic()
    result = m.call(action, args)
    driver_ms = millis(start)
    # A returned success never counts as the expected effect on its own.
    current = state(fixture)
    while millis(start) < driver_ms + 450 and not any((current['textMatches'], current['checked'], current['count'])):
        time.sleep(.025)
        current = state(fixture)
    expected = {'text': current['textMatches'], 'toggle': current['checked'],
                'rename': current['count'] == 0, 'disable': current['count'] == 0}.get(case, current['count'] == 1)
    return {'case': case, 'ms': driver_ms, 'verified': expected, 'driver_error': bool(result.get('isError')),
            'target': current, 'reason': text(result)[:160] if result.get('isError') else ''}


def run() -> Result:
    report: Result = {'time': time.strftime('%Y-%m-%d %H:%M:%S %z'), 'trusted': trusted(), 'drivers': {}}
    if not report['trusted']:
        report['skipped'] = 'macOS accessibility not granted. No input dispatched.'
        return report
    for kind in ('cua', 'ocu'):
        verify(kind)
        with Channel([str(FIXTURE)]) as f, MCP(kind) as m:
            f.receive()
            time.sleep(.4)
            m.discover()
            rows = []
            for test in ['click'] * 6 + ['text', 'toggle'] * 3 + ['disable', 'rename', 'default_wait']:
                row = test_case(m, f, test)
                time.sleep(.2)
                late = state(f)
                row['followup'] = late
                row['system_focus_change'] = system_focused(late)
                if 'target' in row:
                    row['settled'] = all(late[k] == row['target'][k] for k in ('count', 'textMatches', 'checked'))
                rows.append(row)
                if row['system_focus_change'] or row.get('status'):
                    break
            report['drivers'][kind] = {'rows': rows, 'warm_verified_clicks': stats([
                r['ms'] for r in rows[1:] if r['case'] == 'click' and r.get('verified')])}
    return report


if __name__ == '__main__':
    print(json.dumps(run(), ensure_ascii=False, indent=2))
