"""Recompute the observed counts without macOS permissions or access to any user app."""
from collections import defaultdict
import json
from pathlib import Path
from typing import Any


def main() -> None:
    if not __debug__:
        raise RuntimeError('Run without -O so all evidence checks execute')
    groups: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for line in Path(__file__).with_name('results.jsonl').read_text().splitlines():
        row = json.loads(line)
        groups[row['series']].append(row)
    for name, rows in groups.items():
        assert sum('display' in r for r in rows) == sum(r.get('display_released', False) for r in rows), name
        assert all(r['restored'] for r in rows if 'restored' in r), name
    for name in ('official', 'base', 'word-official'):
        rows = [r for r in groups[name] if 'response' in r]
        assert len(rows) == (2 if name == 'base' else 4)
        assert all(r['response']['reason'] == 'context_menu_would_raise_window' and
                   r['response']['effect'] == 'refused' and not r['menu_frames'] for r in rows)
    fixture = [r for r in groups['experiment'] if 'app' in r]
    assert len(fixture) == 4
    assert all(r['opened'] == r['action'] == r['closed'] == int(r['virtual']) for r in fixture)
    assert all(r['response']['effect'] == 'refused' for r in fixture if not r['virtual'])
    paired = [r for name, rows in groups.items() if name.startswith('paired-') for r in rows]
    assert sum('excluded' in r for r in paired) == 1
    observations = [r for r in paired if 'input' in r]
    assert len(observations) == 11
    for r in observations:
        assert r['closed'] and r['selected'] and r['menu'] == 1 and r['items'] == 20
        assert r['front'] and r['key'] and not any(r[k] for k in ('lost', 'moved', 'switches', 'overlap', 'missing'))
        assert r['key_open']['target'] > 0 and r['key_final']['unknown'] == 0
    for early in (False, True):
        runs = [r for r in observations if ('early' in r['series']) == early]
        assert len(runs) == (6 if early else 5)
        times = [r['key_open']['longestUs'] / 1000 for r in runs]
        print('early' if early else 'geometry', len(times), 'samples, observed ms', min(times), max(times))
    controls = [r for r in observations if r['input'] != 'system']
    assert len(controls) == 4 and all(r['retained'] and r['font_dialog'] for r in controls)
    assert all(r['during'] == [0, 1] for r in controls if r['input'] == 'pid')
    system = [r for r in observations if r['input'] == 'system']
    assert len(system) == 7 and all(r['pre'] == r['post'] == [0, 1] and r['during'][0] == 0 for r in system)
    counts = [sum(r['during'][1] == received and r['retained'] == retained for r in system)
              for received, retained in [(1, 0), (0, 1), (1, 1)]]
    assert counts == [5, 2, 0]
    print('system click only / menu only / both', counts)
    context, = [r for r in groups['command-context'] if 'context' in r]
    assert context['context'] and context['dialog'] and context['matches'] == 1 and context['closed']
    bars = [r for r in groups['bar-verified'] if 'context' in r]
    assert len(bars) == 2 and all(not r['context'] and r['dialog'] and r['closed'] and
        r['click'] == [0, 1] and r['key_final']['switches'] == 0 and not r['moved'] for r in bars)
    print('Cua item and menu bar controls verified')


if __name__ == '__main__':
    main()
