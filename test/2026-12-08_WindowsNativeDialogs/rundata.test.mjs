import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { randomUUID } from 'node:crypto';
import { test } from 'node:test';

// Tests run sequentially: the production module snapshots its settings path at import.
async function fixture(t) {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'astrion-rundata-test-'));
  const settingsFile = path.join(root, 'settings', 'rundata.json');
  const source = path.join(root, 'source');
  const target = path.join(root, 'target');
  const saved = {
    settings: process.env.ASTRION_DESKTOP_SETTINGS_FILE,
    data: process.env.ASTRION_DESKTOP_DATA_ROOT
  };
  process.env.ASTRION_DESKTOP_SETTINGS_FILE = settingsFile;
  delete process.env.ASTRION_DESKTOP_DATA_ROOT;
  t.after(async () => {
    t.mock.restoreAll();
    for (const [key, value] of [
      ['ASTRION_DESKTOP_SETTINGS_FILE', saved.settings],
      ['ASTRION_DESKTOP_DATA_ROOT', saved.data]
    ]) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
    await fs.rm(root, { recursive: true, force: true });
  });
  await fs.mkdir(path.join(source, 'nested'), { recursive: true });
  await fs.writeFile(path.join(source, 'nested', 'fixture.bin'), Buffer.from([0, 1, 255, 42]));
  await fs.mkdir(path.dirname(settingsFile), { recursive: true });
  await fs.writeFile(settingsFile, JSON.stringify({ data_root: source }));
  const api = await import(`../../desktop-electron/src/rundata.js?test=${randomUUID()}`);
  return {
    root, source, target, settingsFile, api,
    settings: async () => JSON.parse(await fs.readFile(settingsFile, 'utf8'))
  };
}

function rejectMkdir(t, directory, code = 'EPERM') {
  const mkdir = fs.mkdir.bind(fs);
  t.mock.method(fs, 'mkdir', async (value, ...args) => {
    if (path.resolve(value) === directory) {
      throw Object.assign(new Error(`${code}: mkdir ${directory}`), { code });
    }
    return mkdir(value, ...args);
  });
}

async function verifyMigration(f, target = f.target) {
  const result = await f.api.runPendingMigration();
  assert.equal(result, target, (await f.settings()).last_error || 'migration should select the target');
  assert.deepEqual(await fs.readFile(path.join(target, 'nested', 'fixture.bin')), Buffer.from([0, 1, 255, 42]));
  assert.deepEqual(await fs.readFile(path.join(f.source, 'nested', 'fixture.bin')), Buffer.from([0, 1, 255, 42]));
  assert.deepEqual(await f.settings(), { data_root: target, pending_migration: null, last_error: null });
  assert.equal(f.api.getMigrationProgress().phase, 'done');
  assert.equal((await fs.readdir(path.dirname(target))).some((name) => name.startsWith(`.${path.basename(target)}.astrion-migration-`)), false);
}

async function schedule(f, target = f.target) {
  const result = await f.api.applyRunDataRoot({ data_root: target, migrate: true }, {});
  assert.equal(result.restart_required, true);
  assert.equal((await f.api.getRunDataInfo({})).active_path, f.source);
}

test('migration succeeds when mkdir rejects an existing parent (drive-root regression)', async (t) => {
  const f = await fixture(t);
  await schedule(f);
  rejectMkdir(t, f.root);
  await verifyMigration(f);
});

test('migration creates missing nested parent directories', async (t) => {
  const f = await fixture(t);
  const target = path.join(f.root, 'new', 'nested', 'target');
  await schedule(f, target);
  await verifyMigration(f, target);
});

test('existing empty target and metadata are handled', async (t) => {
  const f = await fixture(t);
  await fs.mkdir(f.target);
  await fs.writeFile(path.join(f.target, '.DS_Store'), 'metadata');
  await schedule(f);
  await verifyMigration(f);
});

test('non-migrating selection accepts an existing directory without mkdir', async (t) => {
  const f = await fixture(t);
  await fs.mkdir(f.target);
  rejectMkdir(t, f.target);
  await f.api.applyRunDataRoot({ data_root: f.target, migrate: false }, {});
  assert.equal((await f.settings()).data_root, f.target);
  assert.equal(await f.api.hasPendingMigration({}), false);
});

test('non-migrating selection preserves file and permission errors and prior settings', async (t) => {
  const f = await fixture(t);
  await fs.writeFile(f.target, 'file, not directory');
  await assert.rejects(f.api.applyRunDataRoot({ data_root: f.target }, {}), { code: 'EEXIST' });
  await fs.rm(f.target);
  rejectMkdir(t, f.target, 'EACCES');
  await assert.rejects(f.api.applyRunDataRoot({ data_root: f.target }, {}), { code: 'EACCES' });
  assert.equal((await f.settings()).data_root, f.source);
});

test('a stage permission failure rolls back and preserves source', async (t) => {
  const f = await fixture(t);
  await schedule(f);
  const mkdir = fs.mkdir.bind(fs);
  t.mock.method(fs, 'mkdir', async (value, ...args) => {
    if (path.basename(value).startsWith('.target.astrion-migration-')) {
      throw Object.assign(new Error('EACCES: staging directory denied'), { code: 'EACCES' });
    }
    return mkdir(value, ...args);
  });
  assert.equal(await f.api.runPendingMigration(), f.source);
  assert.match((await f.settings()).last_error, /EACCES/);
  assert.equal((await f.settings()).pending_migration, null);
  assert.equal(f.api.getMigrationProgress().phase, 'error');
  assert.deepEqual(await fs.readFile(path.join(f.source, 'nested', 'fixture.bin')), Buffer.from([0, 1, 255, 42]));
  assert.equal((await fs.readdir(f.root)).some((name) => name.includes('.astrion-migration-')), false);
});

test('failed copy removes its staging directory and restores source configuration', async (t) => {
  const f = await fixture(t);
  await schedule(f);
  t.mock.method(fs, 'cp', async () => { throw new Error('injected copy failure'); });
  assert.equal(await f.api.runPendingMigration(), f.source);
  assert.deepEqual(await f.settings(), { data_root: f.source, pending_migration: null, last_error: 'injected copy failure' });
  assert.equal((await fs.readdir(f.root)).some((name) => name.includes('.astrion-migration-')), false);
  assert.equal(f.api.getMigrationProgress().phase, 'error');
});

test('nonempty target is rejected without changing stored configuration', async (t) => {
  const f = await fixture(t);
  await fs.mkdir(f.target);
  await fs.writeFile(path.join(f.target, 'keep.txt'), 'keep');
  await assert.rejects(f.api.applyRunDataRoot({ data_root: f.target, migrate: true }, {}), /target_not_empty/);
  assert.equal((await f.settings()).data_root, f.source);
  assert.equal(await fs.readFile(path.join(f.target, 'keep.txt'), 'utf8'), 'keep');
});

const driveRoot = process.env.ASTRION_TEST_DRIVE_ROOT;
test('Windows native migration into a first-level drive directory', {
  skip: process.platform !== 'win32' || !driveRoot
}, async (t) => {
  assert.equal(path.resolve(driveRoot), path.parse(path.resolve(driveRoot)).root);
  const f = await fixture(t);
  const target = path.join(driveRoot, `astrion-rundata-test-${randomUUID()}`);
  t.after(async () => { await fs.rm(target, { recursive: true, force: true }); });
  await schedule(f, target);
  await verifyMigration(f, target);
});
