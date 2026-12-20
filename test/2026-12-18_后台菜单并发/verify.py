"""Recompute the reported results with the Python standard library. No GUI or network."""
from collections import Counter
import hashlib
import json
from pathlib import Path
from statistics import median

HERE = Path(__file__).resolve().parent
Row = dict[str, object]
INDEX = 'a4a99ded0b5fb408ee71ff208314ece2d13f13786b1d29f433073b42dd749bda'
PATCH = 'e1d3045707c3bf8b04a21c88140b101dc786637c21f8a136259882ca48fd40f1'


def digest(name: str) -> str:
    return hashlib.sha256((HERE / name).read_bytes()).hexdigest()


def check(test: bool, msg: str) -> None:
    if not test:
        raise ValueError(msg)


def load() -> tuple[list[dict], list[dict]]:
    check(digest('series.json') == INDEX, 'index or driver digests changed')
    check(digest('focus-v5.patch') == PATCH, 'different patch')
    index = json.loads((HERE / 'series.json').read_text(encoding='utf-8'))
    check(digest('results.jsonl') == index['data_sha256'], 'measurements changed')
    series = index['series']
    rows = [json.loads(line) for line in (HERE / 'results.jsonl').read_text().splitlines()]
    check(len(series) == 59 and len(index['drivers']) == 8, 'incomplete index')
    counts = Counter()
    main = []
    for r in rows:
        s = r['series']
        counts[s] += 1
        group = series[s]
        check(r['version'] == group['driver'] and r['run'] == counts[s], s)
        if group['diagnostic']:
            check(r['app'] == 'native', 'diagnostic target mismatch')
        if group['excluded'] or 'excluded' in r:
            continue
        check(group['released'] or group['physical'], 'missing cleanup')
        if r['app'] == 'word':
            check(group['restored'] == group['rows'], 'Word frame not restored')
        check(r['samples'] > 0 and r['unknown'] == 0 and r['total_us'] >= r['us'] >= 0, s)
        check(r['front'] and not (r['switches'] or r['moved']), 'front or pointer changed')
        if 'timing' in r:
            v = r['timing']
            check(v['key'] and not v['unknown'] and v['lower'] <= v['us'] <= v['upper'], s)
        main.append(r)
    check(all(counts[k] == g['rows'] for k, g in series.items()), 'missing row')
    return rows, main


def paired(r: dict) -> bool:
    return (r['mode'] == 'system' and r['pre'] == r['post'] == [0, 1]
            and r['during'] is not None and r['during'][0] == 0)


def menu(r: dict, phase: str = 'layers') -> bool:
    # The color well has a persistent layer-101 panel. Keep it out of the menu cohort.
    return 101 in r[phase] and r['case'] != 'color.point'


def main() -> None:
    rows, kept = load()
    distinct = lambda rs: len({(r['app'], r['case']) for r in rs})
    check((len(rows), len(kept), distinct(rows), distinct(kept)) == (240, 212, 70, 66), 'coverage')
    check(sum('excluded' in r for r in rows) == 4, 'calibrations')
    checks = [r for r in kept if paired(r)]
    opened = [r for r in checks if menu(r)]
    check(len(checks) == 80 and len(opened) == 43, 'paired observations')
    check(all(r['during'] == [0, 1] and not menu(r, 'remaining') for r in opened), 'menu survival')
    check(Counter(r['version'] for r in opened) == dict(official=8, fast=8, wide=3, final=3,
                                                       shared=18, lab5=3), 'menu groups')
    panels = [r for r in checks if r['app'] == 'word' and r['layers'] == [0]]
    check(len({r['case'] for r in panels}) == 11 and all(
        not r['us'] and r['during'] == [0, 1] and r['remaining'] == [0]
        and r['open']['windows'] == r['after']['windows'] == 2 for r in panels), 'Word panels')
    wrong = Counter(r['code'] for r in kept if r['error'] and menu(r))
    check(wrong == dict(tool_invocation_failed=19, target_occluded=6), 'effect vs error')
    check({r['series'] for r in kept if r['lost'] or not r['key_after']} == {'n4', 'n5', 'n6'}, 'long episodes')
    check(sum('timing' in r for r in kept) == 63, 'second observer')
    for version in ('official', 'shared', 'lab5'):
        values = [r['us'] for r in kept if r['version'] == version and menu(r, 'seen')]
        print(version, 'n / min / median / max (us) / below 10 ms', len(values), min(values),
              median(values), max(values), sum(x < 10000 for x in values))
        if version == 'shared':
            check((len(values), median(values), max(values)) == (31, 3341, 150101), 'V5 timings')
            check(sum(x < 10000 for x in values) == 30, 'outliers')
    for name in ('native-base', 'native5', 'p5', 'context5', 'bar-regular', 'bar5-choose'):
        group = [r for r in kept if r['series'] == name]
        check(bool(group) and all(r['end'].get('hits') == 1 for r in group), 'missing command ' + name)
    for name in ('guard5', 'physical5'):
        group = [r for r in kept if r['series'] == name]
        check(len(group) == 3 and all(r['effect'] == 'refused' and not r['seen'] and not r['us']
                                      for r in group), 'guard behavior')
    word = {r['case']: r['open']['items'] for r in kept if r['series'] == 'w5'}
    check(word == {'font.arrow': 401, 'size.arrow': 37, 'quick.ax': 15, 'format.ax': 23}, 'Word menu items')
    check(all(r['end']['hits'] == 1 and r['us'] == 0 for r in kept if r['case'] == 'bar.invoke'), 'direct call')
    for name in ('c2', 'e-repeat'):
        page = {r['case']: r['end']['page'] for r in kept if r['series'] == name}
        check(page['select.value'] == 'Select417' and page['custom.ax'] == page['context.right'] == 'Done417', name)
    after = (HERE / 'trace-after.txt').read_text()
    check('guard count=2' in (HERE / 'trace-before.txt').read_text() and 'guard count=2' not in after
          and after.count('early=true released=true') == 3, 'guard trace')
    print('OK 240 records / 212 retained / 80 paired / 43 menus / 11 Word panels / 25 errors with an open menu')


if __name__ == '__main__':
    main()
