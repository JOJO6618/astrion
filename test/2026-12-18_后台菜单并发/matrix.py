"""Create the per-entry comparison without mixing stages or changing measurements."""
from collections import Counter
from verify import HERE, load, menu, paired


def summarize(rows: list[dict]) -> str:
    if not rows:
        return '—'
    findings = Counter()
    for r in rows:
        if menu(r):
            findings['菜单'] += 1
        elif menu(r, 'seen'):
            findings['菜单短现'] += 1
        elif r['effect'] == 'refused':
            findings['拒绝'] += 1
        elif r['open'].get('page') == 'Open417':
            findings['自绘'] += 1
        elif r['layers'] or r['open'].get('color'):
            findings['面板'] += 1
        elif r['end'].get('hits') or r['end'].get('comboTextSelected') or (
                r['end'].get('page') == 'Select417' and r['case'] == 'select.value'):
            findings['回读成功'] += 1
        else:
            findings['未确认'] += 1
    times = sorted(r['us'] / 1000 for r in rows)
    span = f'{times[0]:.2f}' if times[0] == times[-1] else f'{times[0]:.2f}–{times[-1]:.2f}'
    effects = '、'.join(f'{k}×{v}' for k, v in findings.items())
    return f'{effects} · {span}'


def clicks(rows: list[dict]) -> str:
    values = []
    for r in rows:
        if not paired(r):
            continue
        if menu(r):
            state = '菜单保留' if menu(r, 'remaining') else '菜单关闭'
        elif r['layers'] or r['open'].get('color'):
            state = '面板保留' if r['remaining'] or r['after'].get('color') else '面板关闭'
        elif r['open'].get('page') == 'Open417':
            state = '自绘保留' if r['after'].get('page') == 'Open417' else '自绘关闭'
        elif menu(r, 'seen'):
            state = '点击前已关'
        else:
            state = '无展开证据'
        values.append(('收到，' if r['during'][1] == 1 else '未计数，') + state)
    return '、'.join(f'{k}×{v}' for k, v in Counter(values).items()) or '—'


def render() -> str:
    all_rows, kept = load()
    lines = ['# 70 种应用与操作组合', '',
             '键盘偏离按毫秒列出本组最小至最大观测值。0 表示未采到，横线表示本列没有可用样本。保留报错后真实展开及点击前自行关闭的结果。', '',
             '仅展示官方发行版与第五版主补丁。并发栏合计这两版中前后空白对照完整、左键确实发出的记录。其余版本和排除原因见 [报告](README.md) 与 [记录索引](series.json)。末列列出对应 [数据](results.jsonl) 行号，含早期版本和探索样本。', '',
             '`.ax` 按元素操作，`.point` 点击截图位置，`.arrow` 点击控件右缘，`.show` 请求展开菜单，`.right` 右键，`.value` 直接设值，`.invoke` 直接执行菜单路径。元素控件的类型由系统报告。', '']
    for app, title in [('native', 'AppKit 与 SwiftUI'), ('word', 'Word'), ('chrome', 'Chrome'), ('electron', 'Electron')]:
        lines.extend([f'## {title}', '', '| 入口 | AX 角色 | 官方 · ms | 第五版 · ms | 有效前台点击 | 数据行 |', '|---|---|---|---|---|---|'])
        for case in sorted({r['case'] for r in all_rows if r['app'] == app}):
            def match(r: dict) -> bool:
                return r['app'] == app and r['case'] == case
            cohort = [r for r in kept if match(r) and r['version'] in ('official', 'shared')]
            roles = sorted({r['role'] for r in all_rows if match(r) and 'role' in r})
            refs = ', '.join(str(i) for i, r in enumerate(all_rows, 1) if match(r))
            cells = [summarize([r for r in cohort if r['version'] == v]) for v in ('official', 'shared')]
            if not cohort:
                cells[0] = '仅探索'
            lines.append(f"| `{case}` | {', '.join(roles)} | {cells[0]} | {cells[1]} | {clicks(cohort)} | {refs} |")
        lines.append('')
    return '\n'.join(lines)


if __name__ == '__main__':
    result = HERE / 'MATRIX.md'
    if result.exists():
        if result.read_text(encoding='utf-8') != render():
            raise ValueError('table differs from the recorded data')
    else:
        with result.open('x', encoding='utf-8') as output:
            output.write(render())
    print('MATRIX.md OK')
