// Run with Electron and an isolated --user-data-dir. Never load the user's settings.
import assert from 'node:assert/strict';
import { app } from 'electron';
import fs from 'node:fs/promises';
import path from 'node:path';
import os from 'node:os';

async function verify(root) {
  const file = path.join(root, 'settings.json');
  process.env.ASTRION_DESKTOP_SETTINGS_FILE = file;
  delete process.env.ASTRION_DESKTOP_DATA_ROOT;
  const initial = { data_root: root, pending_migration: null, last_error: 'verification_failed' };
  await fs.writeFile(file, JSON.stringify(initial));
  const { startBridge } = await import('../../desktop-electron/src/bridge.js');
  const port = await startBridge({ isPackaged: false, version: 'test' });
  assert.ok(port);
  const call = async (route, body) => {
    const response = await fetch(`http://127.0.0.1:${port}/rundata/${route}`, body && {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body)
    });
    assert.equal(response.status, 200);
    return response.json();
  };
  const info = await call('info');
  assert.equal(info.last_error, initial.last_error);
  assert.equal((await call('dismiss-error', { error_id: 'stale' })).dismissed, false);
  assert.equal((await call('dismiss-error', { error_id: info.last_error_id })).dismissed, true);
  assert.equal((await call('info')).last_error, null);
  assert.deepEqual(JSON.parse(await fs.readFile(file, 'utf8')), { ...initial, last_error: null });
  console.log('Electron migration record round trip passed');
}

app.whenReady().then(async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'astrion-bridge-'));
  try {
    await verify(root);
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
}).then(() => app.exit(0), error => {
  console.error(error);
  app.exit(1);
});
