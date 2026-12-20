"""Check process lifecycle and the handling of an invalid, fixture-scoped window."""
import hashlib
import json
import platform
import subprocess
import time
from typing import Any, Dict

from observe import inspect, millis, state, stats
from transport import BUNDLE, CUA, FIXTURE, MCP, OCU, ROOT, Channel, text

FILES = {
    'cua': ('cua.tar.gz', CUA, 'b4b5601b61bf9320120c1c192c2bc32b453a60c3b9edc9280c9aacef7249211c',
            'https://github.com/trycua/cua/releases/download/cua-driver-rs-v0.76.3/cua-driver-rs-0.76.3-darwin-arm64.tar.gz'),
    'ocu': ('ocu.zip', OCU, '2a1fb4b2741dec27922f7df4b72aa84c14d8c0173fcd84497177e2d842288cbb',
            'https://github.com/iFurySt/open-computer-use/releases/download/v1.1.7/Open-Computer-Use-1.1.7-macOS-universal.app.zip'),
}


def verify(kind: str) -> Dict[str, Any]:
    archive, exe, expected, url = FILES[kind]
    path = ROOT / archive
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    if digest != expected:
        raise RuntimeError(f'{kind}: unexpected release artifact')
    bundle = exe.parents[2]
    subprocess.run(['codesign', '--verify', '--deep', '--strict', str(bundle)], check=True)
    info = subprocess.run(['codesign', '-dv', '--verbose=3', str(bundle)], check=True,
                          capture_output=True, text=True).stderr.splitlines()
    return {'archive': url, 'sha256': digest, 'archive_bytes': path.stat().st_size,
            'verified_signature': [line for line in info if line.startswith(('Authority=', 'Identifier='))],
            'architectures': subprocess.check_output(['lipo', '-archs', str(exe)], text=True).split(),
            'executable_bytes': exe.stat().st_size}


def check(kind: str, fixture: Channel) -> Dict[str, Any]:
    result = verify(kind)
    times, exits = [], []
    for i in range(6):
        started = time.monotonic()
        with MCP(kind) as m:
            tools = m.discover()
            times.append(millis(started))
            if i == 0:
                result['version'] = m.version
                result['tool_count'] = len(tools)
                result['parameters'] = {k: sorted(t['properties']) for k, t in tools.items() if k in (
                    'get_window_state', 'get_app_state', 'click', 'type_text', 'set_value',
                    'press_key', 'scroll', 'drag', 'list_windows', 'verify_state')}
                if kind == 'ocu':
                    result['window_semantics'] = tools['get_app_state']['properties']['window_id']['description']
                else:
                    result['window_semantics'] = tools['click']['properties']['element_token']['description']
                target = state(fixture, 'reset')
                valid = inspect(m, target, 'tree')
                result['target_error'] = bool(valid.get('isError'))
                result['target_degraded'] = bool(valid.get('structuredContent', {}).get('degraded'))
                # Keep the genuine PID / bundle and provide an unassigned window number.
                # Never target any other actual window. No mutation is attempted.
                bad = inspect(m, dict(target, window=2147483647), 'tree')
                result['missing_window'] = {'error': bool(bad.get('isError')),
                                            'message': text(bad)[:250],
                                            'returned_fixture': 'ProbeText' in text(bad)}
                result['fixture_after'] = state(fixture)
        exits.append(m.proc.returncode)
    result['startup_and_tool_list'] = stats(times)
    result['exit_codes'] = exits
    return result


if __name__ == '__main__':
    with Channel([str(FIXTURE)]) as proc:
        proc.receive()
        print(json.dumps({'macOS': platform.mac_ver()[0], 'time': time.strftime('%Y-%m-%d %H:%M:%S %z'),
                          'fixture': BUNDLE, 'drivers': {k: check(k, proc) for k in FILES}},
                         ensure_ascii=False, indent=2))
