import assert from 'node:assert/strict';
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { previewEnvironment } from '../../desktop-electron/src/computer-use/preview-profile.js';
import { quickSettingsPath } from '../../desktop-electron/src/quick/config.js';
import { productionRustPaths } from '../../desktop-electron/src/rust-backend.js';

// Use a disposable home. rundata.js resolves its defaults on import.
async function desktop(t) {
  const home = await mkdtemp(join(os.tmpdir(), 'cu-desktop-root-'));
  t.after(() => rm(home, { recursive: true, force: true }));
  t.mock.method(os, 'homedir', () => home);
  const saved = process.env.ASTRION_DESKTOP_SETTINGS_FILE;
  t.after(() => {
    if (saved !== undefined) process.env.ASTRION_DESKTOP_SETTINGS_FILE = saved;
  });
  delete process.env.ASTRION_DESKTOP_SETTINGS_FILE;
  const api = await import(
    `../../desktop-electron/src/rundata.js?home=${encodeURIComponent(home)}`
  );
  assert.equal(api.DEFAULT_DATA_ROOT, join(home, '.astrion/astrion-desktop'));
  return { home, api };
}

test('a normal preview supplies no private paths and resolves the desktop defaults', async (t) => {
  const { home, api } = await desktop(t);
  const env = previewEnvironment(undefined);
  assert.deepEqual(env, {});
  const root = await api.resolveRunDataRoot(env);
  assert.equal(root, join(home, '.astrion/astrion-desktop'));
  const paths = productionRustPaths(root, env);
  assert.equal(paths.dataDir, join(root, 'host/data'));
  assert.equal(paths.logsDir, join(root, 'host/logs'));
  assert.equal(paths.registry, join(root, 'config/host_workspaces.json'));
  assert.equal(quickSettingsPath('darwin', env), join(home, '.astrion/quick-entry.json'));
  assert.equal((await api.getRunDataInfo(env)).env_locked, false);
});

test('the saved desktop root and explicit overrides retain their normal priority', async (t) => {
  const { home, api } = await desktop(t);
  const stored = join(home, 'User Data');
  await mkdir(join(home, '.astrion'));
  await writeFile(
    join(home, '.astrion/rundata_settings.json'),
    JSON.stringify({ data_root: stored })
  );
  const env = previewEnvironment(undefined);
  assert.equal(await api.resolveRunDataRoot(env), stored);
  const explicit = join(home, 'test-data');
  assert.equal(
    await api.resolveRunDataRoot({ ASTRION_DESKTOP_DATA_ROOT: explicit, ...env }),
    explicit
  );
  const isolated = previewEnvironment(join(home, 'automation'));
  assert.equal(await api.resolveRunDataRoot(isolated), join(home, 'automation/data'));
  assert.throws(() => previewEnvironment(''), /absolute/);
});
