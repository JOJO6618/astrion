import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import config from '../../desktop-electron/electron-builder.win.cjs';
import { assertMatchingKeyId } from '../../desktop-electron/legacy-updater/check-key-id.mjs';
import { stageRustResources } from '../../desktop-electron/scripts/prepare_rust_backend.mjs';

const desktop = fileURLToPath(new URL('../../desktop-electron/', import.meta.url));
const read = name => readFileSync(join(desktop, name), 'utf8');
const legacy = JSON.parse(read('legacy-updater/updater.json'));
const bin = join(desktop, 'legacy-updater/node_modules/@tauri-apps/cli/tauri.js');
function temporary(t) {
  const dir = mkdtempSync(join(tmpdir(), 'astrion-retirement-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

test('existing installations keep the original identity, public key, endpoint and NSIS upgrade path', () => {
  assert.equal(config.appId, legacy.identifier);
  assert.equal(legacy.identifier, 'com.astrion.desktop');
  const updater = legacy.plugins.updater;
  assert.deepEqual(updater.endpoints, ['https://astrion.cyjai.com/downloads/latest-{{target}}-{{arch}}.json']);
  assert.equal(updater.windows.installMode, 'passive');
  assert.equal(createHash('sha256').update(updater.pubkey).digest('hex'),
    'd2d501546766667c7b7538e0189b48d3fe2cbd56ff69243b87050ecb046c169c');
  assert.equal(config.nsis.deleteAppDataOnUninstall, false);
  const hooks = read(config.nsis.include);
  for (const marker of ['"/UPDATE"', '"/R"', '$AstrionLegacyDirectory == $INSTDIR']) assert.ok(hooks.includes(marker));
});

test('both packagers retain their resources and Windows includes the standalone helper', t => {
  for (const name of [config.win.icon, config.nsis.installerIcon, 'assets/icon.icns']) {
    assert.ok(existsSync(join(desktop, name)), name);
  }
  const resources = new Map(config.extraResources.map(({ from, to }) => [to, from]));
  assert.equal(resources.get('astrion-windows-helper.exe'), '.cache/astrion-windows-helper.exe');
  const manifest = JSON.parse(read(join(resources.get('browser-migration-extension'), 'manifest.json')));
  assert.equal(manifest.manifest_version, 3);
  const root = join(temporary(t), 'resources');
  stageRustResources(root);
  assert.ok(existsSync(join(root, 'prompts/main_agent/static.txt')));
  const main = read('native/windows-helper/src/main.rs');
  for (const name of ['keyboard', 'wgc', 'image', 'capture_windows']) {
    assert.ok(main.includes(`mod ${name};`));
    assert.ok(existsSync(join(desktop, 'native/windows-helper/src', `${name}.rs`)));
  }
  assert.doesNotMatch(main, /src-tauri/);
});

test('real signer accepts a disposable matching key ID and rejects the unrelated release ID', {
  skip: !existsSync(bin) && 'Install the isolated legacy-updater package to exercise the signing CLI'
}, t => {
  const dir = temporary(t);
  const key = join(dir, 'temporary.key');
  const file = join(dir, 'test artifact');
  writeFileSync(file, 'fixture');
  const run = args => execFileSync(process.execPath, [bin, 'signer', ...args], {
    cwd: dir, env: { PATH: process.env.PATH, SystemRoot: process.env.SystemRoot, CI: 'true' },
    stdio: 'ignore', timeout: 30000
  });
  run(['generate', '--ci', '-p', 'fixture-only', '-w', key]);
  run(['sign', '-f', key, '-p', 'fixture-only', file]);
  const signature = readFileSync(`${file}.sig`, 'utf8');
  assertMatchingKeyId(signature, readFileSync(`${key}.pub`, 'utf8'));
  assert.throws(() => assertMatchingKeyId(signature, legacy.plugins.updater.pubkey), /does not match/);
  assert.throws(() => assertMatchingKeyId('', legacy.plugins.updater.pubkey), /Expected/);
});
