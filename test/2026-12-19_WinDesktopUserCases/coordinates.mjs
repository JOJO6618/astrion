// Exercise the actual patched Cua source, including its upstream tests, without input.
import { execFileSync } from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const cache = path.resolve('desktop-electron/.cache');
const { fingerprint } = JSON.parse(fs.readFileSync(path.join(cache, 'computer-use/driver.json')));
assert.match(fingerprint, /^[0-9a-f]{64}$/);
const source = path.join(
  cache,
  `cua-build-${fingerprint}/libs/cua-driver/rust/crates/platform-windows/src/virtualdesk.rs`
);
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'astrion-virtualdesk-'));
try {
  const tests = path.join(dir, 'pixels.rs');
  const binary = path.join(dir, 'pixels.exe');
  fs.writeFileSync(
    tests,
    `#[path = ${JSON.stringify(source)}]
mod virtualdesk;

#[test]
fn sendinput_preserves_every_pixel() {
    for width in [1, 2, 3, 1280, 1440, 1920, 2560, 3840, 5120, 7680, 65535, 65536] {
        for pixel in 0..width {
            let (x, y) = virtualdesk::to_virtualdesk_absolute(
                pixel - 1920, pixel, -1920, 0, width, width,
            );
            assert_eq!(x, y);
            assert_eq!(i64::from(x) * i64::from(width) / 65536, i64::from(pixel));
        }
    }
}
`
  );
  execFileSync('rustc', ['--edition=2021', '--test', tests, '-o', binary], { stdio: 'inherit' });
  execFileSync(binary, [], { stdio: 'inherit' });
} finally {
  fs.rmSync(dir, { recursive: true, force: true, maxRetries: 4 });
}
