"""Each case gets a new, initially inactive target. Retain the adapter only."""
import json
import time
from typing import Any, Dict

from actions import test_case, trusted
from contracts import verify
from observe import state, stats
from transport import FIXTURE, MCP, Channel


def trial(driver: MCP, case: str) -> Dict[str, Any]:
    with Channel([str(FIXTURE)]) as f:
        target = f.receive()
        time.sleep(.30)
        if target['pid'] != f.proc.pid or target['active']:
            raise RuntimeError('target not in background at startup')
        result = test_case(driver, f, case)
        time.sleep(.20)
        last = state(f)
        result['followup'] = last
        result['system_focus_change'] = any(last[k] for k in (
            'isFront', 'key', 'keyEvents', 'workspaceActivations', 'frontSamples'))
        if 'target' in result:
            result['settled'] = all(last[k] == result['target'][k] for k in ('count', 'checked', 'textMatches'))
        return result


def run() -> Dict[str, Any]:
    if not trusted():
        raise RuntimeError('Missing macOS accessibility authorization')
    results = {}
    for k in ['cua', 'ocu']:
        verify(k)
        with MCP(k) as driver:
            driver.discover()
            rows = []
            for case in ['click'] * 6 + ['text', 'toggle', 'disable', 'rename', 'default_wait']:
                row = trial(driver, case)
                rows.append(row)
                if row['system_focus_change']:
                    break
            results[k] = {'cases': rows, 'verified_clicks': stats([r['ms'] for r in rows
                          if r['case'] == 'click' and r.get('verified') and r.get('settled')]),
                          'front_samples': sum(r['followup']['frontSamples'] for r in rows),
                          'total_samples': sum(r['followup']['samples'] for r in rows)}
    return {'time': time.strftime('%Y-%m-%d %H:%M:%S %z'), 'drivers': results}


if __name__ == '__main__':
    print(json.dumps(run(), ensure_ascii=False, indent=2))
