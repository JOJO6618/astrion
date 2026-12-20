import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { tmpdir } from 'node:os';
import { randomUUID } from 'node:crypto';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import {
  installedMac,
  resolveMac,
  verifyMacEntry
} from '../../desktop-electron/src/computer-use/mac-apps.js';
import {
  beginMacLaunch,
  pendingMacLaunch,
  stableMacWindow
} from '../../desktop-electron/src/computer-use/mac-launch.js';

const fileId = (file) => {
  const st = fs.statSync(file, { bigint: true });
  return `${st.dev}:${st.ino}`;
};
function setup(t) {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(tmpdir(), 'mac-launch-')));
  t.after(() => fs.rmSync(root, { force: true, recursive: true }));
  const entries = ['One', 'Two'].map((folder) => {
    const bundle = path.join(root, folder, '演示.app');
    const executable = path.join(bundle, 'Contents/MacOS/Example');
    fs.mkdirSync(path.dirname(executable), { recursive: true });
    fs.writeFileSync(executable, 'fixture only');
    return {
      name: '演示',
      aliases: ['Example', '示例'],
      bundle: 'org.test.example',
      path: bundle,
      executable,
      file_id: fileId(bundle),
      exe_id: fileId(executable),
      version: folder,
      sources: ['spotlight']
    };
  });
  const app = { ...entries[0], known: true, pid: 401, instance: 'launcher' };
  const helper = {
    pid: 402,
    instance: 'receiver',
    name: 'Renderer',
    bundle: 'org.test.renderer',
    path: '/Renderer.app',
    known: true
  };
  const bounds = { x: 10, y: 20, width: 350, height: 220 };
  const raw = { apps: [], windows: [], screens: [{ id: 1, uuid: 'd', scale: 1, bounds }] };
  const calls = [],
    grants = [];
  const platform = {
    async native(op, args) {
      if (op === 'inventory') return structuredClone(raw);
      if (op === 'window_ids')
        return {
          windows: raw.windows
            .filter((w) => w.pid === args.pid)
            .map((w) => ({ id: w.id, minimized: false, subrole: 'AXStandardWindow' }))
        };
      if (op === 'installed')
        return { installed: [...entries, entries[0]], errors: ['spotlight_timeout'] };
      if (op === 'resolve') return entries.find((item) => item.path === args.path) ?? entries[0];
      if (op === 'launch_evidence') return { processes: [] };
      assert.fail(`unexpected ${op}`);
    },
    async cua(_, name, args, signal, before) {
      before();
      calls.push({ name, args });
      if (name === 'launch_app') {
        app.started_ms = Date.now();
        return { data: await platform.launch() };
      }
      return { data: { effect: 'confirmed' } };
    }
  };
  const info = { workspace: 'ws', conversation: 'conv', readonly: false };
  const policy = new Policy(null, async (target) => {
    grants.push(target.path);
    return 1;
  });
  policy.probe(info).enabled = true;
  const d = new Controller(platform, policy, { update() {} });
  const s = d.get(identity(info));
  const call = (action, args) =>
    d.call({ ...info, id: randomUUID(), request: { action, arguments: args } });
  const window = (item, id, title = 'Main') => ({
    pid: item.pid,
    id,
    title,
    onScreen: true,
    bounds
  });
  return { d, s, policy, app, helper, entries, raw, calls, grants, platform, call, window };
}

test('localized names, bundle IDs, aliases, page tokens, duplicates, partial discovery and refresh', async (t) => {
  const f = setup(t);
  f.raw.apps = [f.app];
  f.raw.windows = [f.window(f.app, 1)];
  const opts = { include_installed: true, app: '示例', limit: 1 };
  const r = await f.call('list', opts);
  assert.equal(r.total, 2);
  assert.equal(r.apps[0].windows.length, 1);
  assert.equal(r.installed[0].running, true);
  assert.equal(r.installed[0].has_window, true);
  assert.equal(r.complete, false);
  assert.deepEqual(r.errors, ['spotlight_timeout']);
  const next = await f.call('list', { ...opts, cursor: r.next_cursor });
  assert.notEqual(next.installed[0].launch_ref, r.installed[0].launch_ref);
  assert.equal(next.next_cursor, null);
  assert.equal(
    (await f.call('list', { ...opts, app: 'wrong', cursor: r.next_cursor })).code,
    'expired_cursor'
  );
  for (const app of ['EXAMPLE', 'org.test.example', '演示'])
    assert.equal((await f.call('list', { ...opts, app })).total, 2);
  assert.equal((await f.call('wait_for', { app: '示例', timeout_ms: 0 })).condition, 'satisfied');
  assert.equal(
    (await f.call('launch_app', { bundle_id: f.app.bundle })).code,
    'ambiguous_application'
  );
  const launch_ref = next.installed[0].launch_ref;
  const ctx = { s: f.s, signal: new AbortController().signal };
  const chosen = await resolveMac(f.platform, ctx, { launch_ref });
  assert.equal(chosen.path, f.entries[1].path);
  assert.equal(
    (await f.call('launch_app', { launch_ref, bundle_id: 'other' })).code,
    'launch_entry_changed'
  );
  await f.call('list', { ...opts, refresh: true });
  assert.equal((await f.call('launch_app', { launch_ref })).code, 'expired_launch_ref');
  assert.equal(f.grants.length, 0);
  assert.equal(f.calls.length, 0);
});

test('application references are conversation bound and replacement during permission is refused', async (t) => {
  const f = setup(t);
  const list = await installedMac(f.platform, f.s, f.raw, {}, new AbortController().signal);
  const launch_ref = list.installed[0].launch_ref;
  await assert.rejects(
    resolveMac(f.platform, { s: {}, signal: new AbortController().signal }, { launch_ref }),
    { code: 'expired_launch_ref' }
  );
  verifyMacEntry(f.entries[0]);
  f.policy.ask = async () => {
    fs.renameSync(f.entries[0].executable, f.entries[0].executable + '.original');
    fs.writeFileSync(f.entries[0].executable, 'replaced');
    return 1;
  };
  const r = await f.call('launch_app', { launch_ref });
  assert.equal(r.code, 'launch_entry_changed');
  assert.equal(f.calls.length, 0);
});

test('a matching new process and stable AX window can be confirmed and claimed', async (t) => {
  const f = setup(t);
  f.platform.launch = () => {
    f.raw.apps = [f.app];
    f.raw.windows = [f.window(f.app, 47)];
    return { pid: f.app.pid, windows: [{ window_id: 47 }] };
  };
  const r = await f.call('launch_app', { bundle_id: f.app.bundle });
  assert.equal(r.verified, true);
  assert.equal(r.created, true);
  assert.equal(r.windows[0].owned, true);
  assert.equal(f.calls[0].args.name, f.app.path);
  assert.equal(f.s.pendingLaunch, null);
});

test('launcher A exits, child B shows window C after reparenting, no authority crosses the handoff', async (t) => {
  const f = setup(t);
  f.platform.launch = async () => {
    f.helper.started_ms = Date.now();
    f.raw.apps = [f.helper];
    f.raw.windows = [f.window(f.helper, 92, 'Document C')];
    const base = f.platform.native;
    f.platform.native = async (op, args) =>
      op === 'launch_evidence'
        ? {
            processes: [
              { ...f.helper, ancestors: [{ pid: f.app.pid, started_ms: f.app.started_ms }] }
            ]
          }
        : base(op, args);
    await new Promise((resolve) => setTimeout(resolve, 210));
    return { pid: f.app.pid };
  };
  const r = await f.call('launch_app', { bundle_id: f.app.bundle });
  assert.equal(r.verified, false);
  assert.equal(r.reason, 'possible_handoff');
  const [window] = r.candidates;
  assert.equal(window.evidence, 'descendant');
  assert.equal(window.owned, false);
  assert.equal(window.title, 'Document C');
  assert.equal(f.d.instances.size + f.d.owners.size, 0);
  assert.deepEqual(f.grants, [f.app.path]);
  const seen = await f.call('wait_for', { app: 'Example', timeout_ms: 0 });
  assert.equal(seen.pending_launch.candidates[0].window_ref, window.window_ref);
  assert.equal(
    (await f.call('list', {})).pending_launch.candidates[0].window_ref,
    window.window_ref
  );
  assert.equal(f.calls.length, 1);
  assert.ok((await f.call('type', { text: 'fixture', window_ref: window.window_ref })).success);
  assert.deepEqual(f.grants, [f.app.path, f.helper.path]);
});

test('a process without a window is not a verified launch, later windows only appear as evidence', async (t) => {
  const f = setup(t);
  f.platform.launch = () => {
    f.raw.apps = [f.app];
    return { pid: f.app.pid };
  };
  const r = await f.call('launch_app', { bundle_id: f.app.bundle });
  assert.equal(r.verified, false);
  assert.equal(r.reason, 'instance_without_confirmed_window');
  assert.equal(r.running, true);
  f.raw.windows = [f.window(f.app, 50)];
  const pending = (await f.call('list', {})).pending_launch;
  assert.equal(pending.candidates[0].evidence, 'receipt_window');
  assert.equal(pending.candidates[0].owned, false);
  f.s.pendingLaunch.expires = 0;
  assert.equal((await f.call('list', {})).pending_launch, undefined);
  assert.equal(f.calls.length, 1);
});

test('new window on an existing receiver is a hint, not an activation or a new instance', async (t) => {
  const f = setup(t);
  f.raw.apps = [f.helper];
  f.raw.windows = [f.window(f.helper, 1, 'Already open')];
  const before = await f.d.inventory(f.s);
  const signal = new AbortController().signal;
  beginMacLaunch(f.s, f.app, before, f.platform, signal)({ pid: f.app.pid });
  f.helper.front = true;
  assert.deepEqual(pendingMacLaunch(f.d, f.s, await f.d.inventory(f.s), signal).candidates, []);
  f.raw.windows.push(f.window(f.helper, 2, 'New document'));
  const pending = pendingMacLaunch(f.d, f.s, await f.d.inventory(f.s), signal);
  assert.deepEqual(
    pending.candidates.map((w) => w.evidence),
    ['existing_app_changed']
  );
  assert.equal(pending.verified, false);
  f.helper.ownedByHost = true;
  assert.deepEqual(pendingMacLaunch(f.d, f.s, await f.d.inventory(f.s), signal).candidates, []);
});

test('a splash, an AX mismatch, a minimized window or a changed window cannot pass the stability check', async (t) => {
  const f = setup(t);
  const launch = { entry: f.app, pid: f.app.pid, windows: new Map() };
  const w = { ...f.window(f.app, 2, 'Loading…'), key: 'one' };
  const ax = { windows: [{ id: 2, subrole: 'AXStandardWindow' }] };
  const stable = (time) => stableMacWindow(launch, f.app, [w], ax, time);
  assert.equal(stable(0), false);
  w.title = 'Main';
  assert.equal(stable(500), false);
  ax.windows[0].minimized = true;
  assert.equal(stable(1000), false);
  ax.windows[0].minimized = false;
  assert.equal(stable(1500), false);
  w.key = 'two';
  assert.equal(stable(2000), false);
  assert.equal(stable(2500), true);
  ax.windows[0].id = 7;
  assert.equal(stable(3000), false);
});

test('launch needs consecutive evidence even when the same window comes back after a gap', async (t) => {
  const f = setup(t);
  let sample = 0;
  const start = Date.now();
  t.mock.method(Date, 'now', () => start + sample * 500);
  f.platform.launch = () => {
    f.raw.apps = [f.app];
    f.raw.windows = [f.window(f.app, 47)];
    return { pid: f.app.pid };
  };
  const native = f.platform.native;
  f.platform.native = async (op, args) => {
    const result = await native(op, args);
    if (op === 'inventory' && f.calls.length) {
      sample++;
      if (sample === 2) result.windows = [];
      if (sample === 4) result.apps = [];
    }
    if (op === 'window_ids' && sample === 6) return { windows: [] };
    return result;
  };
  const result = await f.call('launch_app', { bundle_id: f.app.bundle });
  assert.equal(result.verified, true);
  assert.equal(sample, 8);
  assert.equal(f.calls.length, 1);
});
