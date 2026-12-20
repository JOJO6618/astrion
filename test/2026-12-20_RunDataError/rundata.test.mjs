import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';

const previousError = "EPERM: operation not permitted, mkdir 'E:\\'";

async function fixture(t) {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'astrion-history-'));
  const file = path.join(root, 'rundata_settings.json');
  const before = process.env.ASTRION_DESKTOP_SETTINGS_FILE;
  process.env.ASTRION_DESKTOP_SETTINGS_FILE = file;
  t.after(async () => {
    if (before === undefined) delete process.env.ASTRION_DESKTOP_SETTINGS_FILE;
    else process.env.ASTRION_DESKTOP_SETTINGS_FILE = before;
    await fs.rm(root, { recursive: true, force: true });
  });
  const load = () => import(`../../desktop-electron/src/rundata.js?fixture=${randomUUID()}`);
  const initial = {
    data_root: path.join(root, 'original'), pending_migration: null,
    last_error: previousError, other: { keep: true }
  };
  const save = data => fs.writeFile(file, JSON.stringify(data));
  const read = async () => JSON.parse(await fs.readFile(file, 'utf8'));
  await save(initial);
  const api = await load();
  const info = await api.getRunDataInfo({});
  const dismiss = () => api.dismissRunDataError({ error_id: info.last_error_id }, {});
  return { root, file, initial, save, read, api, info, dismiss, load };
}

test('opening settings is read-only, clearing survives restart and preserves all other fields', async t => {
  const f = await fixture(t);
  assert.equal(f.info.last_error, previousError);
  assert.ok(f.info.last_error_id);
  assert.deepEqual(await f.api.getRunDataInfo({}), f.info);
  assert.deepEqual(await f.read(), f.initial);
  assert.equal((await f.dismiss()).dismissed, true);
  assert.equal((await f.dismiss()).dismissed, true);
  assert.deepEqual(await f.read(), { ...f.initial, last_error: null });
  const info = await (await f.load()).getRunDataInfo({});
  assert.equal(info.last_error, null);
  assert.equal(info.last_error_id, null);
  assert.equal(info.active_path, f.initial.data_root);
});

test('stale windows cannot clear a newer failure or a pending migration', async t => {
  const f = await fixture(t);
  const newer = { ...f.initial, last_error: 'verification_failed' };
  await f.save(newer);
  assert.equal((await f.dismiss()).dismissed, false);
  assert.deepEqual(await f.read(), newer);
  const pending = { ...newer, pending_migration: { from: f.root, to: f.initial.data_root } };
  await f.save(pending);
  const info = await f.api.getRunDataInfo({});
  assert.equal((await f.api.dismissRunDataError({ error_id: info.last_error_id }, {})).dismissed, false);
  assert.deepEqual(await f.read(), pending);
});

test('an environment override and failed writes keep the record available for retry', async t => {
  const f = await fixture(t);
  const env = { ASTRION_DESKTOP_DATA_ROOT: f.root };
  assert.equal((await f.api.getRunDataInfo(env)).last_error, null);
  await assert.rejects(f.api.dismissRunDataError({ error_id: f.info.last_error_id }, env), /environment_locked/);
  const write = t.mock.method(fs, 'writeFile', async () => { throw new Error('EACCES'); });
  await assert.rejects(f.dismiss(), /EACCES/);
  write.mock.restore();
  assert.deepEqual(await f.read(), f.initial);
  assert.equal((await f.dismiss()).dismissed, true);
});

test('clearing cannot undo a concurrent directory switch', async t => {
  const f = await fixture(t);
  const target = path.join(f.root, 'new');
  await Promise.all([f.api.applyRunDataRoot({ data_root: target, migrate: true }, {}), f.dismiss()]);
  assert.deepEqual(await f.read(), {
    data_root: target, pending_migration: { from: f.initial.data_root, to: target }, last_error: null
  });
});
