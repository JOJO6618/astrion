"""Export only allowlisted counters and symbols. Run in the original measurement checkout."""
import hashlib
import json
from pathlib import Path
import re

HERE = Path(__file__).resolve().parent
EXP = HERE.parents[1] / '_experiments'
OUT = EXP / 'cu-menu-matrix'
BIN = {
    'official': EXP / 'cu-mac/cua/CuaDriver.app/Contents/MacOS/cua-driver',
    'base': EXP / 'cu-menu-lab/cua-driver-base',
    **{name: OUT / ('cua-' + name) for name in ('fast', 'wide', 'final', 'probe', 'shared', 'lab5')},
}
EXPLORE = {
    'c1': 'browser_setup', 'ws': 'operator_busy', 'e1': 'incomplete_browser_cleanup',
    'c-date': 'color_panel_cleanup', 'n3': 'value_case_allowlist', 'w1': 'panel_cleanup',
    'wide-system': 'idle_check_stopped', 'ns': 'old_click_protocol',
}
FIELDS = set('app case mode version physical role code error effect route disturbed ms baseline open after end layers remaining seen peak samples us max_gap target unknown other key_after total_us lost switches moved front pre during post branch choice excluded timing'.split())
STATE = set('page popupResponder hits closes front dialogs popOpens comboOpens key depth sheet menus popover items opens windows color popup menuWindows comboTextSelected'.split())
TIMING = set('us gap lower upper edgeGap key target other changes samples unknown'.split())


def validate(value: object) -> None:
    if isinstance(value, dict):
        for k, v in value.items():
            if k not in STATE | TIMING:
                raise ValueError('unrecognized counter')
            validate(v)
    elif isinstance(value, list):
        if not all(isinstance(n, int) for n in value):
            raise ValueError('unexpected sequence')
    elif isinstance(value, str):
        if not re.fullmatch(r'[a-zA-Z0-9_.-]{1,60}', value):
            raise ValueError('unexpected text')
    elif value is not None and not isinstance(value, int):
        raise ValueError('unexpected value')


def main() -> None:
    hashes = {k: hashlib.sha256(v.read_bytes()).hexdigest() for k, v in BIN.items()}
    samples, series = [], {}
    for path in sorted(OUT.glob('*.jsonl')):
        name = path.stem
        data = [json.loads(line) for line in path.read_text(encoding='utf-8').splitlines() if line]
        driver, = [r for r in data if 'driver' in r]
        version = driver['driver']
        physical = any(r.get('physical') for r in data)
        restored = [r['restored'] for r in data if 'restored' in r]
        released = any(r.get('display_released') for r in data)
        if driver['sha256'] != hashes[version] or not all(restored):
            raise ValueError('driver or restoration mismatch ' + name)
        if name not in EXPLORE and not (released or physical):
            raise ValueError('incomplete series ' + name)
        rows = [r for r in data if 'case' in r]
        series[name] = dict(driver=version, diagnostic=version in ('lab5', 'wide', 'probe'),
                            control=any(r.get('control') for r in data), physical=physical,
                            released=released, restored=len(restored), rows=len(rows),
                            excluded=EXPLORE.get(name), raw_sha256=hashlib.sha256(path.read_bytes()).hexdigest())
        for index, row in enumerate(rows, 1):
            if set(row) - FIELDS or row['version'] != version:
                raise ValueError('unexpected field ' + name)
            for value in row.values():
                validate(value)
            samples.append(json.dumps(dict(series=name, run=index, **row), separators=(',', ':'), sort_keys=True))
    payload = ('\n'.join(samples) + '\n').encode()
    meta = dict(drivers=hashes, series=series, data_sha256=hashlib.sha256(payload).hexdigest())
    for name, blob in [('results.jsonl', payload), ('series.json', (json.dumps(meta, indent=2, sort_keys=True) + '\n').encode())]:
        dest = HERE / name
        if dest.exists():
            if dest.read_bytes() != blob:
                raise ValueError('existing data changed ' + name)
        else:
            with dest.open('xb') as handle:
                handle.write(blob)
    print(len(samples), 'records in', len(series), 'series', meta['data_sha256'])


if __name__ == '__main__':
    main()
