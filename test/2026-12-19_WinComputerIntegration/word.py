"""Independent Word readback of two controller clicks on a temporary selection."""
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / '2026-12-19_WinCuaApps'))
from targets import application


def check_word() -> None:
    with tempfile.TemporaryDirectory() as root, application('word', Path(root)) as t:
        original = bool(t.doc.Range(0, 7).Font.Bold)
        for expected in (not original, original):
            t.check()
            assert t.doc.Application.Selection.Text == 'Astrion'
            subprocess.run(['node', str(HERE / 'word.mjs'), str(t.pid), str(t.h), t.marker],
                           check=True, timeout=42)
            t.check()
            assert bool(t.doc.Range(0, 7).Font.Bold) == expected
            assert t.doc.Content.Text.strip() == 'AstrionProbe417'
        print('PASS Word COM verified toggle, restore and intact text')


if __name__ == '__main__':
    check_word()
