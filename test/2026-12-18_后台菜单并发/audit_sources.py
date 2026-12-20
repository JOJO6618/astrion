"""Offline source audit in the lab checkout. Never edit a built driver or its sources."""
import difflib
import hashlib
from pathlib import Path
import subprocess
import tarfile
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
OUT = ROOT / '_experiments/cu-menu-matrix'
ARCHIVE = ROOT / '_experiments/cu-menu-lab/rust-c41cbc0c.tar.gz'
RUST = Path('libs/cua-driver/rust')
MAC = RUST / 'crates/platform-macos/src'
FILES = [MAC / name for name in ('key_focus_guard.rs', 'key_focus_guard/dedicated.rs',
                                  'tools/click.rs', 'tools/right_click.rs', 'tools/menu_raise.rs')]
LOCK = '76c650298510761f8d881ae12e2d3504c3a97aac58b7b9c4a383e3c01df0c8c4'


def require(condition: bool, why: str) -> None:
    if not condition:
        raise RuntimeError(why)


def capture(root: Path) -> dict[Path, bytes]:
    return {p: (root / p).read_bytes() for p in FILES if (root / p).is_file()}


def main() -> None:
    with tarfile.open(ARCHIVE) as tar:
        def get(p: Path) -> bytes:
            fp = tar.extractfile(str(p))
            if fp is None:
                raise FileNotFoundError(p)
            return fp.read()
        require(hashlib.sha256(get(RUST / 'Cargo.lock')).hexdigest() == LOCK, 'wrong lock')
        original = {p: get(p) for p in FILES if str(p) in tar.getnames()}
    require(len(original) == 4 and FILES[1] not in original, 'unexpected source tree')
    actual = capture(OUT / 'shared-src')
    different = {p for p in FILES if original.get(p) != actual.get(p)}
    require(different == set(FILES[:3]), 'unexpected candidate scope')
    combined = ''.join(''.join(difflib.unified_diff(
        original.get(p, b'').decode().splitlines(True), actual[p].decode().splitlines(True),
        f'a/{p}' if p in original else '/dev/null', f'b/{p}')) for p in FILES[:3])
    require(all(word not in combined for word in ('fixture_popup', 'Matrix417', 'CUA_LAB_CONTROL',
                                                 'settle_context_click', 'M417')), 'diagnostic leaked')
    dst = HERE / 'focus-v5.patch'
    if not dst.exists():
        with dst.open('x', encoding='utf-8') as fh:
            fh.write(combined)
    require(dst.read_bytes() == combined.encode(), 'stale combined patch')
    for name, patches in {
        'src': ['scoped-focus'],
        'fixture-src': ['scoped-focus', 'fixture-only'],
        'final-src': ['scoped-focus', 'context-settle'],
        'probe-src': ['scoped-focus', 'fixture-only', 'context-settle'],
        'shared-src': ['scoped-focus', 'pixel-routes'],
        'lab5-src': ['focus-v5', 'fixture-only'],
        'combined': ['focus-v5'],
    }.items():
        with tempfile.TemporaryDirectory(dir=OUT) as td:
            tree = Path(td)
            for p, content in original.items():
                (tree / p).parent.mkdir(parents=True, exist_ok=True)
                (tree / p).write_bytes(content)
            for reverse in (False, True):
                for stem in (patches[::-1] if reverse else patches):
                    cmd = ['git', 'apply', '--directory=' + str(tree.relative_to(ROOT))]
                    if reverse:
                        cmd.append('--reverse')
                    patch = str(HERE / (stem + '.patch'))
                    subprocess.run([*cmd, '--check', patch], cwd=ROOT, check=True)
                    subprocess.run([*cmd, patch], cwd=ROOT, check=True)
                expected = actual if name == 'combined' else capture(OUT / name)
                require(capture(tree) == (original if reverse else expected), name)
            print(name, 'apply + byte equality + reverse OK')
    print(dst.name, hashlib.sha256(dst.read_bytes()).hexdigest())


if __name__ == '__main__':
    main()
