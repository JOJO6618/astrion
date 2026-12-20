"""Compare an existing driver and a fresh driver on the very same relaunched window."""
import json
import time
from typing import Any, Dict

from actions import reference, trusted
from contracts import verify
from observe import inspect
from transport import BUNDLE, FIXTURE, Channel, MCP, text


def observe(driver: MCP, target: Dict[str, Any]) -> Dict[str, Any]:
    response = inspect(driver, target, 'tree')
    return {'located': bool(reference(driver.kind, response, 'Increment')),
            'error': text(response)[:180] if response.get('isError') else ''}


def retry(kind: str) -> list:
    verify(kind)
    rows = []
    with MCP(kind) as driver:
        driver.discover()
        for i in range(3):
            with Channel([str(FIXTURE)]) as fixture:
                target = fixture.receive()
                time.sleep(.45)
                row = {'pid': target['pid'], 'window': target['window'], 'existing': observe(driver, target)}
                if i > 0:
                    args = {'pid': target['pid']} if kind == 'cua' else {'app': BUNDLE}
                    result = driver.call('list_windows', args)
                    row['window_list_has_target'] = str(target['window']) in text(result)
                    time.sleep(.65)
                    row['existing_retry'] = observe(driver, target)
                    with MCP(kind) as fresh:
                        fresh.discover()
                        row['new_driver'] = observe(fresh, target)
                rows.append(row)
    return rows


if __name__ == '__main__':
    if not trusted():
        raise RuntimeError('No accessibility grant')
    print(json.dumps({k: retry(k) for k in ('cua', 'ocu')}, indent=2, ensure_ascii=False))
