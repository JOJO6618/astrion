"""Named follow-up groups. Keep the fixture-only binary away from third-party apps."""
import argparse
from contextlib import redirect_stdout
import re

from batch import DRIVERS, OUT, check, report, run

DRIVERS.update(shared=OUT / 'cua-shared', lab5=OUT / 'cua-lab5')
GROUPS = {
    'pixel': ('native', 'choose', 'pull.point toolbar.point nested.point plain.point'),
    'toolbar': ('native', 'choose', 'toolbar.point'),
    'nested': ('native', 'choose', 'nested.point'),
    'pull': ('native', 'choose', 'pull.point'),
    'pixel-system': ('native', 'system', 'pull.point toolbar.point nested.point'),
    'native': ('native', 'choose', 'plain.ax pull.ax segment.ax toolbar.ax nested.ax bar.invoke'),
    'native-system': ('native', 'system', 'pull.ax segment.ax toolbar.ax nested.ax'),
    'panels': ('native', 'system', 'comboButton.ax popover.ax sheet.ax color.ax bar.invoke'),
    'guard': ('native', 'idle', 'popup.ax swift.ax editor.right'),
    'context': ('native', 'choose', 'editor.right editor.right editor.right popup.ax swift.ax'),
    'context-system': ('native', 'system', 'editor.right popup.ax swift.ax'),
    'chrome': ('chrome', 'system', 'select.arrow default.right default.right context.right'),
    'chrome-choose': ('chrome', 'choose', 'select.ax select.value custom.ax context.right default.right'),
    'electron': ('electron', 'system', 'select.arrow default.right custom.ax'),
    'electron-choose': ('electron', 'choose', 'select.ax select.value custom.ax context.right'),
    'word': ('word', 'system', 'font.arrow size.arrow quick.ax format.ax'),
    'bar': ('word', 'system', 'format.ax'),
}


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument('series')
    parser.add_argument('version', choices=('official', 'base', 'shared', 'lab5', 'fast', 'wide'))
    parser.add_argument('group', choices=GROUPS)
    parser.add_argument('--physical', action='store_true')
    a = parser.parse_args()
    a.app, a.mode, cases = GROUPS[a.group]
    a.cases = cases.split()
    a.control = False
    check(not a.physical or a.group == 'guard', 'physical_guard_only')
    check(a.version not in ('lab5', 'wide') or a.app == 'native', 'diagnostic_native_only')
    check(bool(re.fullmatch(r'[a-z0-9-]+', a.series)), 'invalid_series')
    with (OUT / (a.series + '.jsonl')).open('x', encoding='utf-8') as f, redirect_stdout(f):
        try:
            run(a)
        except Exception as exc:
            report(stopped=str(exc) if re.fullmatch(r'\w+', str(exc)) else type(exc).__name__)
            raise


if __name__ == '__main__':
    main()
