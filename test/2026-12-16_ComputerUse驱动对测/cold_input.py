"""Measure targeted text insertion with no previous click or set_value."""
import json
import os
import time
from typing import Any, Dict

from actions import reference, trusted
from contracts import verify
from observe import inspect, state
from readback import trial
from transport import FIXTURE, MCP, Channel, text


def run() -> Dict[str, Any]:
    if not trusted():
        raise RuntimeError('Missing macOS accessibility authorization')
    os.environ['OPEN_COMPUTER_USE_ACTION_READ_BACK'] = '0'
    result: Dict[str, Any] = {}
    for kind in ['cua', 'ocu']:
        verify(kind)
        rows = []
        for _ in range(3):
            with Channel([str(FIXTURE)]) as f, MCP(kind) as m:
                target = f.receive()
                m.discover()
                time.sleep(.45)
                if target['pid'] != f.proc.pid or target['key'] or target['isFront']:
                    raise RuntimeError('unexpected initial target')
                snapshot = inspect(m, target, 'tree')
                if not reference(kind, snapshot, 'ProbeText'):
                    raise RuntimeError('missing expected text field')
                # OCU addresses a window's focused field, not a token. Require it to own focus.
                if kind == 'ocu' and not any('focused UI element' in line and 'ProbeText' in line
                                              for line in text(snapshot).splitlines()):
                    rows.append({'skipped': 'ProbeText not identified as focused'})
                    continue
                row = trial(f, m, 'type_text')
                time.sleep(1.0)
                row['late'] = late = state(f)
                rows.append(row)
                if late['isFront'] or late['workspaceActivations'] or late['frontSamples'] or late['key']:
                    break
        result[kind] = rows
    return {'time': time.strftime('%F %T %z'), 'drivers': result}


if __name__ == '__main__':
    print(json.dumps(run(), ensure_ascii=False, indent=2))
