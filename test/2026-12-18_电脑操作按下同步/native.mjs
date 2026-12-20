// Run the native transport tests with upstream's thread-local event capture.
// Prepare a disposable test crate so shipped sources and fingerprints stay untouched.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { prepareCuaSource } from '../../desktop-electron/scripts/cua_driver.mjs';

if (process.platform !== 'darwin' || process.arch !== 'arm64')
  throw Error('Requires Apple Silicon');
const { tree } = prepareCuaSource();
const cache = path.resolve('desktop-electron/.cache');
const target = path.resolve(process.env.CARGO_TARGET_DIR || path.join(cache, 'cu-test-target'));
const tmp = fs.mkdtempSync(path.join(cache, 'cu-press-test-'));
try {
  fs.cpSync(tree, tmp, { recursive: true });
  const cwd = path.join(tmp, 'libs/cua-driver/rust');
  const input = path.join(cwd, 'crates/platform-macos/src/input');
  fs.copyFileSync(new URL('native.rs', import.meta.url), path.join(input, 'astrion_press_test.rs'));
  fs.appendFileSync(
    path.join(input, 'mouse.rs'),
    '\n#[cfg(test)]\n#[path = "astrion_press_test.rs"]\nmod astrion_press_test;\n'
  );
  const run = (name, filters) =>
    execFileSync(
      'cargo',
      [
        '+stable',
        'test',
        '--locked',
        '--offline',
        '-p',
        name,
        '--lib',
        '--',
        '--test-threads=1',
        ...filters
      ],
      { cwd, stdio: 'inherit', env: { ...process.env, CARGO_TARGET_DIR: target } }
    );
  run('platform-macos', [
    'astrion_press_test',
    'key_focus_guard',
    'menu_raise',
    'tools::click::tests',
    'background_right_click'
  ]);
  run('cua-driver-core', ['astrion_focus']);
} finally {
  fs.rmSync(tmp, { recursive: true, force: true });
}
