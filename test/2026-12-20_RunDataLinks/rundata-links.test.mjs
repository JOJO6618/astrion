import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';

const windows = process.platform === 'win32';
const drive = windows && process.env.ASTRION_TEST_DRIVE_ROOT;

async function fixture(t) {
  const root = await fs.realpath(await fs.mkdtemp(path.join(os.tmpdir(), 'astrion-links-')));
  const source = path.join(root, 'old');
  const outer = drive ? await fs.mkdtemp(path.join(drive, 'astrion-links-')) : root;
  const target = path.join(outer, 'new');
  const settings = path.join(root, 'settings.json');
  const oldEnv = { ...process.env };
  process.env.ASTRION_DESKTOP_SETTINGS_FILE = settings;
  delete process.env.ASTRION_DESKTOP_DATA_ROOT;
  t.after(async () => {
    t.mock.restoreAll();
    for (const key of ['ASTRION_DESKTOP_SETTINGS_FILE', 'ASTRION_DESKTOP_DATA_ROOT']) {
      if (oldEnv[key] === undefined) delete process.env[key];
      else process.env[key] = oldEnv[key];
    }
    if (outer !== root) await fs.rm(outer, { recursive: true, force: true });
    await fs.rm(root, { recursive: true, force: true });
  });
  const personal = path.join('host', 'users', 'host', 'personal', 'memory');
  const project = path.join('host', 'users', 'host', 'projects', 'default', 'data');
  await fs.mkdir(path.join(source, project), { recursive: true });
  await fs.mkdir(path.join(source, personal), { recursive: true });
  await fs.writeFile(settings, JSON.stringify({ data_root: source }));
  const api = await import(`../../desktop-electron/src/rundata.js?test=${randomUUID()}`);
  await api.applyRunDataRoot({ data_root: target, migrate: true });
  async function migrate(success = true) {
    const selected = await api.runPendingMigration();
    const saved = JSON.parse(await fs.readFile(settings, 'utf8'));
    assert.equal(selected, success ? target : source, saved.last_error || 'unexpected selection');
    assert.equal(saved.data_root, selected);
    assert.equal(saved.pending_migration, null);
    assert.equal(api.getMigrationProgress().phase, success ? 'done' : 'error');
    assert.equal((await fs.readdir(outer)).some(name => name.includes('.astrion-migration-')), false);
    if (!success) await assert.rejects(fs.lstat(target), { code: 'ENOENT' });
    return saved.last_error;
  }
  return { root, source, target, personal, project, migrate };
}

// Ordinary Windows accounts may not be able to create the input symlinks either.
// In that case use a real reparse point and substitute just its readlink text.
async function fileAliases(t, pairs) {
  const standIns = new Map();
  for (const [file, alias] of pairs) {
    try {
      await fs.symlink(file, alias, 'file');
    } catch (error) {
      if (!windows || error.code !== 'EPERM') throw error;
      await fs.symlink(path.dirname(file), alias, 'junction');
      standIns.set(alias, file);
    }
  }
  if (standIns.size) {
    t.diagnostic('Windows denied source symlink creation. Using junctions with fixture readlink targets.');
    const readlink = fs.readlink.bind(fs);
    t.mock.method(fs, 'readlink', async (file, ...args) => standIns.get(file) ?? readlink(file, ...args));
  }
}

test('shared files work after relocation and removal of the entire old tree', async t => {
  const { source, target, personal, project, migrate } = await fixture(t);
  t.diagnostic(`Migration ${path.parse(source).root} -> ${path.parse(target).root}`);
  const names = ['memory.md', 'task_memory.md', 'personalization.json'];
  const pairs = names.map(name => [path.join(source, personal, name), path.join(source, project, name)]);
  for (const [index, [file]] of pairs.entries()) await fs.writeFile(file, index ? `fixture-${index}` : '');
  await fs.link(pairs[0][0], path.join(source, 'shared-hard-link'));
  await fileAliases(t, pairs);
  assert.equal(await migrate(), null);
  await fs.writeFile(path.join(target, project, names[0]), 'updated');
  assert.equal(await fs.readFile(pairs[0][0], 'utf8'), '');
  assert.equal(await fs.readFile(path.join(target, 'shared-hard-link'), 'utf8'), 'updated');
  await fs.rename(source, `${source}-retired`);
  for (const [index, name] of names.entries()) {
    const alias = path.join(target, project, name);
    assert.equal(await fs.readFile(alias, 'utf8'), index ? `fixture-${index}` : 'updated');
    await fs.writeFile(path.join(target, personal, name), 'again');
    assert.equal(await fs.readFile(alias, 'utf8'), 'again');
  }
});

test('directory aliases remain valid after the stage is renamed', async t => {
  const { source, target, personal, migrate } = await fixture(t);
  await fs.writeFile(path.join(source, personal, 'entry'), 'inside');
  await fs.symlink(path.join(source, personal), path.join(source, 'alias'), windows ? 'junction' : 'dir');
  if (windows) {
    const symlink = fs.symlink.bind(fs);
    t.mock.method(fs, 'symlink', async (value, dest, type) => {
      if (type !== 'junction') throw Object.assign(new Error('permission denied'), { code: 'EPERM' });
      return symlink(value, dest, type);
    });
  }
  await migrate();
  await fs.rename(source, `${source}-retired`);
  assert.equal(await fs.readFile(path.join(target, 'alias', 'entry'), 'utf8'), 'inside');
  assert.equal(await fs.realpath(path.join(target, 'alias')), await fs.realpath(path.join(target, personal)));
});

test('external targets never become hard links or copies when symlinks are denied', async t => {
  const { root, source, migrate } = await fixture(t);
  const external = path.join(root, 'old-sibling');
  await fs.writeFile(external, 'outside');
  await fileAliases(t, [[external, path.join(source, 'outside')]]);
  t.mock.method(fs, 'symlink', async () => { throw Object.assign(new Error('denied'), { code: 'EPERM' }); });
  assert.match(await migrate(false), /denied/);
  assert.equal(await fs.readFile(external, 'utf8'), 'outside');
});

test('a failed hard link restores the original settings, files and empty target state', async t => {
  const { source, migrate } = await fixture(t);
  const file = path.join(source, 'original');
  await fs.writeFile(file, 'original');
  await fs.link(file, path.join(source, 'other'));
  t.mock.method(fs, 'link', async () => { throw new Error('hard link failed'); });
  assert.match(await migrate(false), /hard link failed/);
  assert.equal(await fs.readFile(file, 'utf8'), 'original');
});

test('a copy with matching size is not a valid hard link', async t => {
  const { source, migrate } = await fixture(t);
  const file = path.join(source, 'original');
  await fs.writeFile(file, 'data');
  await fs.link(file, path.join(source, 'other'));
  t.mock.method(fs, 'link', (file, alias) => fs.copyFile(file, alias));
  assert.match(await migrate(false), /hardlink_verification_failed/);
});

test('relative chains, dangling links and external targets keep their meanings', { skip: windows }, async t => {
  const { root, source, target, project, migrate } = await fixture(t);
  await fs.writeFile(path.join(root, 'external'), 'outside');
  await fs.writeFile(path.join(source, 'file'), 'inside');
  await fs.symlink('file', path.join(source, 'relative'));
  await fs.symlink(path.join(source, 'relative'), path.join(source, project, 'chain'));
  await fs.symlink('missing', path.join(source, 'dangling'));
  await fs.symlink('../external', path.join(source, 'outside'));
  await migrate();
  await fs.rename(source, `${source}-retired`);
  assert.equal(await fs.readFile(path.join(target, project, 'chain'), 'utf8'), 'inside');
  assert.equal(await fs.readlink(path.join(target, 'dangling')), 'missing');
  assert.equal(await fs.readlink(path.join(target, 'outside')), path.join(root, 'external'));
});

test('verification rejects an incorrect link even when counts and bytes match', async t => {
  const { source, personal, project, migrate } = await fixture(t);
  const dir = path.join(source, personal);
  await fs.symlink(dir, path.join(source, 'alias'), windows ? 'junction' : 'dir');
  const symlink = fs.symlink.bind(fs);
  t.mock.method(fs, 'symlink', async (_value, dest) => {
    const wrong = path.join(path.dirname(dest), project);
    return symlink(wrong, dest, windows ? 'junction' : 'dir');
  });
  assert.match(await migrate(false), /symlink_verification_failed/);
});

test('Windows fallback accounts only for alias bytes and still detects a changed file', { skip: !windows }, async t => {
  const { source, personal, project, migrate } = await fixture(t);
  const original = path.join(source, personal, 'memory.md');
  await fs.writeFile(original, 'non-empty');
  await fileAliases(t, [[original, path.join(source, project, 'memory.md')]]);
  t.mock.method(fs, 'symlink', async () => { throw Object.assign(new Error('denied'), { code: 'EPERM' }); });
  const link = fs.link.bind(fs);
  t.mock.method(fs, 'link', async (file, alias) => {
    await link(file, alias);
    await fs.appendFile(alias, 'unexpected');
  });
  assert.equal(await migrate(false), 'verification_failed');
  assert.equal(await fs.readFile(original, 'utf8'), 'non-empty');
});
