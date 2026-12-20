"""Mac-only observation benchmark. stdout is a redacted machine-readable report."""
import base64
import json
import platform
import statistics
import subprocess
import time
from typing import Any, Dict, List

from transport import BUNDLE, FIXTURE, MCP, OCU, ROOT, Channel, driver_env, text

CAPTURE = ROOT / 'Capture'
Result = Dict[str, Any]


def millis(start: float) -> float:
    return round(1000 * (time.monotonic() - start), 2)


def state(fixture: Channel, command: str = 'state') -> Result:
    fixture.send(command)
    ret = fixture.receive()
    if ret['pid'] != fixture.proc.pid or not ret['visible']:
        raise RuntimeError('fixture identity lost')
    return ret


def stats(samples: List[float]) -> Result:
    return {'median_ms': round(statistics.median(samples), 2), 'ms': samples} if samples else {}


def preview(f: Channel, rate: int) -> Result:
    target = state(f, 'reset')
    time.sleep(.12)
    started = time.monotonic()
    with Channel([str(CAPTURE), str(target['pid']), str(target['window']), str(rate)]) as stream:
        initial = stream.receive(4)
        if initial.get('patch') != 'blue':
            raise RuntimeError(f'no initial blue frame: {initial}')
        boot = millis(started)
        delays = []
        for expected in ['red', 'blue'] * 6:
            time.sleep(.09)
            start = time.monotonic()
            state(f, 'increment')
            if stream.receive(2).get('patch') != expected:
                raise RuntimeError('wrong fixture patch')
            delays.append(millis(start))
    return {'fps_limit': rate, 'first_frame_ms': boot, 'changes': len(delays), **stats(delays)}


def inspect(m: MCP, target: Result, mode: str) -> Result:
    if m.kind == 'cua':
        args = dict(pid=target['pid'], window_id=target['window'], include_screenshot=mode == 'screen',
                    include_accessibility_tree=mode != 'screen', tree_format='elements')
        if mode == 'diff':
            args['since'] = 'latest'
        return m.call('get_window_state', args)
    return m.call('get_app_state', dict(app=BUNDLE, window_id=target['window'],
                                        include_ax=mode != 'screen', include_screenshot=mode == 'screen'))


def measure(m: MCP, f: Channel, mode: str) -> Result:
    rows = []
    good = []
    for i in range(7):
        target = state(f, 'reset' if i == 0 else 'increment')
        time.sleep(.16)
        t = time.monotonic()
        answer = inspect(m, target, mode)
        duration = millis(t)
        content = answer.get('structuredContent') or {}
        summary = text(answer)
        row = {'ms': duration, 'error': bool(answer.get('isError')), 'degraded': bool(content.get('degraded'))}
        if row['error']:
            row['reason'] = 'missing_ax' if 'Accessibility permission' in summary else summary[:150]
        elif mode == 'screen':
            encoded = next((p['data'] for p in answer['content'] if p['type'] == 'image'), None)
            if encoded:
                decoded = subprocess.run([CAPTURE, 'decode'], input=base64.b64decode(encoded, validate=True),
                                         capture_output=True, check=True, timeout=6)
                row.update(json.loads(decoded.stdout))
            row['valid'] = row.get('patch') == ('red' if i % 2 else 'blue')
        else:
            tree = summary + json.dumps(content.get('elements') or [], ensure_ascii=False)
            row['elements'] = content.get('element_count')
            row['valid'] = ('Increment' in tree and 'ProbeText' in tree and 'Flag' in tree
                            and not content.get('degraded'))
            if 'kAXErrorAPIDisabled' in str(content.get('degraded_reason')):
                row['reason'] = 'missing_ax'
        if row.get('valid') and i > 0:
            good.append(duration)
        rows.append(row)
        if row.get('reason') == 'missing_ax':
            break
    return {'calls': rows, 'valid': sum(bool(r.get('valid')) for r in rows),
            'warm_success': stats(good)}


def run() -> Result:
    report = {'macOS': platform.mac_ver()[0], 'arch': platform.machine(),
              'time': time.strftime('%Y-%m-%d %H:%M:%S %z'), 'drivers': {}, 'stream': []}
    with Channel([str(FIXTURE)]) as f:
        f.receive()
        time.sleep(.35)
        for name in ['cua', 'ocu']:
            target = state(f, 'reset')
            start = time.monotonic()
            with MCP(name) as m:
                tools = m.discover()
                info = {'version': m.version, 'handshake_ms': millis(start), 'tool_count': len(tools)}
                if name == 'cua':
                    check = m.call('check_permissions', {'prompt': False})
                    info['permissions'] = text(check).splitlines()[:2]
                    args = {'pid': target['pid']}
                else:
                    proc = subprocess.run([OCU, 'doctor', '--json'], capture_output=True,
                                          env=driver_env(), check=True, timeout=6)
                    info['permissions'] = json.loads(proc.stdout)
                    args = {'app': BUNDLE}
                windows = m.call('list_windows', args)
                info['found_target'] = (not windows.get('isError') and str(target['window']) in text(windows))
                info['tree'] = measure(m, f, 'tree')
                info['screen'] = measure(m, f, 'screen')
                info['target_after'] = state(f)
                report['drivers'][name] = info
        for rate in (15, 30):
            try:
                report['stream'].append(preview(f, rate))
            except (RuntimeError, TimeoutError) as e:
                report['stream'].append({'fps_limit': rate, 'error': str(e)})
    return report


if __name__ == '__main__':
    print(json.dumps(run(), ensure_ascii=False, indent=2))
