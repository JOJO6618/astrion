// Explicit build-input test. Only --online fetches the pinned public source.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { revision } from '../../desktop-electron/scripts/cua_driver.mjs';

const expected = 'c4af10ba8128da7647967a51651dbf54f8597356c0d5390cb085ac8bae1a9e2d';
const desktop = path.resolve('desktop-electron');
const cache = path.join(desktop, '.cache');
fs.mkdirSync(cache, { recursive: true });
const root = fs.mkdtempSync(path.join(cache, 'cu-source-test-'));
const isolated = path.join(root, 'desktop-electron');
const source = path.join(isolated, '.cache/cua-source', revision);
const online = process.argv.includes('--online');
try {
  execFileSync('git', ['init', '--quiet', root]);
  for (const name of [
    'scripts/cua_driver.mjs',
    'scripts/mac_target.mjs',
    'native/computer-use/cua'
  ]) {
    fs.cpSync(path.join(desktop, name), path.join(isolated, name), { recursive: true });
  }
  if (!online) {
    const from = process.env.ASTRION_CUA_SOURCE || path.join(cache, 'cua-source', revision);
    fs.cpSync(from, source, { recursive: true });
  }
  delete process.env.ASTRION_CUA_SOURCE;
  const { prepareCuaSource } = await import(
    pathToFileURL(path.join(isolated, 'scripts/cua_driver.mjs'))
  );
  const { tree, fingerprint } = prepareCuaSource();
  assert.equal(fingerprint, expected);
  assert.deepEqual(prepareCuaSource(source), { tree, fingerprint });
  const lock = 'libs/cua-driver/rust/Cargo.lock';
  fs.appendFileSync(path.join(tree, lock), '\n# changed cache\n');
  assert.throws(() => prepareCuaSource(), /Changed Cua build tree/);
  fs.appendFileSync(path.join(source, lock), '\n# changed input\n');
  assert.throws(() => prepareCuaSource(), /Unexpected Cua source/);
  fs.symlinkSync('Cargo.lock', path.join(source, 'libs/cua-driver/rust/extra'));
  assert.throws(() => prepareCuaSource(), /Unsupported Cua source entry/);
  console.log(JSON.stringify({ online, fingerprint, repeat: true, rejectedChanges: 3 }));
} finally {
  fs.rmSync(root, { recursive: true, force: true });
}
