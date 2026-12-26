import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[2]
UNPACK = ROOT / 'scripts/linux-browser/unpack.py'
ENTRY = ROOT / 'scripts/setup-linux.sh'


class InstallTests(unittest.TestCase):
    def test_dry_run_from_another_directory(self):
        user = subprocess.check_output(['id', '-un'], text=True).strip()
        if os.getuid() == 0:
            user = 'nobody'
        result = subprocess.run(['bash', str(ENTRY), '--browser', '--dry-run', '--user', user],
                                cwd='/', text=True, capture_output=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('/usr/local/libexec/astrion-browser/chrome-linux64/chrome', result.stdout)
        self.assertNotIn('existing Linux sandbox', result.stdout)

    def run_unpack(self, extra=None, bad_hash=False, symlink=False):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            archive = root / 'chrome.zip'
            with zipfile.ZipFile(archive, 'w') as z:
                item = zipfile.ZipInfo('chrome-linux64/chrome')
                item.create_system = 3
                item.external_attr = 0o100755 << 16
                z.writestr(item, b'fake chrome')
                if extra:
                    item = zipfile.ZipInfo(extra[0])
                    item.create_system = 3
                    item.external_attr = extra[1] << 16
                    z.writestr(item, b'payload')
            digest = hashlib.sha256(archive.read_bytes()).hexdigest()
            manifest = root / 'manifest.json'
            manifest.write_text(json.dumps({'version': '1.2.3.4', 'sha256': '0' * 64 if bad_hash else digest}))
            stage = root / 'stage'
            stage.mkdir()
            if symlink:
                link = root / 'link.zip'
                link.symlink_to(archive)
                archive = link
            return subprocess.run([sys.executable, str(UNPACK), str(archive), str(manifest), str(stage)],
                                  text=True, capture_output=True)

    def test_valid_archive(self):
        result = self.run_unpack()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(), '1.2.3.4')

    def test_reject_wrong_digest(self):
        self.assertNotEqual(self.run_unpack(bad_hash=True).returncode, 0)

    def test_reject_traversal_and_symlinks(self):
        for extra in [('chrome-linux64/../../escape', 0o100644),
                      ('chrome-linux64/link', 0o120777)]:
            with self.subTest(extra=extra):
                self.assertNotEqual(self.run_unpack(extra=extra).returncode, 0)
        self.assertNotEqual(self.run_unpack(symlink=True).returncode, 0)


if __name__ == '__main__':
    unittest.main()
