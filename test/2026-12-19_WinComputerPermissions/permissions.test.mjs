import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { identity, Policy } from '../../desktop-electron/src/computer-use/policy.js';
import { Platform, fail } from '../../desktop-electron/src/computer-use/platform.js';
import {
  displayNumber,
  shareDesktop
} from '../../desktop-electron/src/computer-use/windows-grants.js';
import { manage } from '../../desktop-electron/src/computer-use/management.js';

const meta = { workspace: 'w', conversation: 'one', readonly: false };
const key = identity(meta),
  nextKey = identity({ ...meta, conversation: 'two' });
const screen = {
  id: 123,
  uuid: '\\\\.\\DISPLAY2',
  number: 2,
  name: 'Display 2',
  interfaces: ['monitorA'],
  bounds: { x: 0, y: 0, width: 800, height: 600 },
  scale: 1
};
const app = {
  known: true,
  name: 'Demo',
  pid: 32100,
  instance: '32100:aaa:demo',
  path: process.execPath,
  bundle: 'demo.exe'
};
const elevated = { ...app, higher_integrity: true, admin_target: true };
const signal = new AbortController().signal;
function directory(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'cu-permissions-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return dir;
}
function enabled(policy) {
  for (const k of [key, nextKey]) policy.data.sessions[k] = { enabled: true };
  return policy;
}

test('friendly GDI names never change the native device identity', () => {
  assert.equal(displayNumber(screen.uuid, 0), 2);
  assert.equal(displayNumber('DISPLAY17', 0), 17);
  assert.equal(displayNumber('other', 2), 3);
});

test('saved desktop access survives app restart, has a physical scope and grants no app control', async (t) => {
  const file = path.join(directory(t), 'policy.json');
  const prompts = [];
  const ask = async (prompt) => {
    prompts.push(prompt);
    return 2;
  };
  let policy = enabled(new Policy(file, ask));
  const share = (k, display, windows, refresh = false) =>
    shareDesktop(
      { policy },
      { s: { key: k }, signal },
      { screens: [display] },
      display,
      windows,
      refresh
    );
  await share(key, screen, [{ app }]);
  assert.equal(prompts[0].kind, 'desktopAccess');
  assert.equal(prompts[0].displayNumber, 2);
  assert.doesNotMatch(JSON.stringify(prompts), /DISPLAY2/);
  assert.equal(policy.allowed(key, app), false);
  policy = new Policy(file, ask);
  const reopened = { ...app, instance: 'new' };
  const other = { ...app, path: 'C:/Other.exe', instance: 'other' };
  const scope = await share(nextKey, { ...screen, id: 555 }, [{ app: reopened }, { app: other }]);
  assert.deepEqual([...scope.instances], ['new']);
  assert.equal(prompts.length, 1);
  await share(nextKey, { ...screen, interfaces: ['monitorB'] }, [{ app }]);
  assert.equal(prompts.length, 2);
  const grant = policy.config().grants[0];
  assert.equal(grant.owner, '*');
  assert.equal(grant.kind, 'desktopAccess');
  policy.update({ revoke: grant.id });
  await share(key, screen, [{ app }]);
  assert.equal(prompts.length, 3);
});

test('conversation-only desktop expansion does not extend a global grant', async () => {
  const choices = [2, 1];
  const policy = enabled(new Policy(null, async () => choices.shift()));
  const other = { ...app, path: 'C:/Other.exe', instance: 'other' };
  const share = (k, apps, refresh) =>
    shareDesktop(
      { policy },
      { s: { key: k }, signal },
      { screens: [screen] },
      screen,
      apps.map((app) => ({ app })),
      refresh
    );
  await share(key, [app], false);
  assert.equal((await share(key, [app, other], true)).instances.size, 2);
  assert.equal((await share(nextKey, [app, other], false)).instances.size, 1);
  assert.deepEqual(
    policy.config().grants.map((g) => g.owner),
    ['*', key]
  );
});

test('application approval never silently elevates and old normal grants survive a scoped upgrade', async (t) => {
  const file = path.join(directory(t), 'policy.json');
  const prompts = [];
  const policy = enabled(
    new Policy(file, async (a) => {
      prompts.push(a.kind);
      return a.admin_target ? 1 : 2;
    })
  );
  await policy.permit(key, app, signal);
  assert.equal(policy.allowed(key, elevated), false);
  await policy.permit(key, elevated, signal);
  await policy.permit(key, elevated, signal);
  assert.deepEqual(prompts, [undefined, 'adminAccess']);
  const loaded = new Policy(file, async () => 0);
  assert.ok(loaded.allowed(key, elevated));
  assert.ok(loaded.allowed(nextKey, app));
  assert.ok(!loaded.allowed(nextKey, elevated));
  loaded.update({ revoke: loaded.config().grants.find((g) => g.kind === 'adminAccess').id });
  assert.ok(!loaded.allowed(key, elevated));
  assert.ok(loaded.allowed(key, app));
});

test('always allow administrator covers normal mode but not an image replacement', async (t) => {
  const image = path.join(directory(t), 'demo.exe');
  fs.writeFileSync(image, 'inert sample');
  const policy = enabled(new Policy(null, async () => 2));
  const a = { ...elevated, path: image };
  await policy.permit(key, a, signal);
  assert.ok(policy.allowed(nextKey, { ...a, admin_target: false }));
  assert.ok(policy.allowed(nextKey, a));
  fs.appendFileSync(image, 'changed');
  assert.equal(policy.allowed(key, a), false);
});

function fixture() {
  const calls = [];
  const policy = enabled(
    new Policy(null, async (p) => {
      calls.push(p.kind ?? 'app');
      return 1;
    })
  );
  const raw = {
    screens: [screen],
    apps: [elevated],
    windows: [{ id: 7, pid: app.pid, bounds: screen.bounds, onScreen: true, foreground: true }],
    desktop_ready: true
  };
  const platform = {
    windows: true,
    async native(op) {
      if (op === 'inventory') return structuredClone(raw);
      if (op === 'check_target' || op === 'inspect')
        return { bounds: screen.bounds, unlocked: true, foreground: true, hit: true };
      throw Error(op);
    },
    async ensureAdmin() {
      if (this.adminDriver) return false;
      calls.push('uac');
      this.adminDriver = {};
      return true;
    },
    adminSession(k) {
      return this.adminDriver ? k : null;
    },
    async adminCua(k, target, name, args, signal, before) {
      assert.equal(target.instance, app.instance);
      assert.equal(target.id, 7);
      await before();
      calls.push(`admin:${name}`);
      return {
        data: {
          pid: app.pid,
          window_id: 7,
          elements: [{ role: 'Button', label: 'OK', element_token: 'current' }]
        }
      };
    },
    async cua(k, name, args, signal, before) {
      await before();
      calls.push(`normal:${name}`);
      return { data: { pid: app.pid, window_id: 7 } };
    },
    close() {}
  };
  const d = new Controller(platform, policy, { update() {}, pointer() {} });
  const call = (action, args = {}, options = {}) =>
    d.call({ ...meta, ...options, id: 'r', request: { action, arguments: args } });
  return { call, platform, policy, calls, raw, d };
}

test('UAC requires a fresh observation, then dispatches only to the approved driver', async () => {
  const f = fixture();
  const w = (await f.call('list')).apps[0].windows[0];
  assert.equal(w.administrator, true);
  const target = { window_ref: w.window_ref };
  const action = { ...target, key: '7' };
  assert.equal((await f.call('press_key', action, { readonly: true })).code, 'readonly_denied');
  await f.call('snapshot', target);
  assert.deepEqual(f.calls, ['normal:get_window_state']);
  const first = await f.call('press_key', action);
  assert.equal(first.code, 'admin_ready_reobserve');
  assert.equal(first.dispatch, 'not_dispatched');
  const snap = await f.call('snapshot', target);
  assert.ok(snap.success, snap.error);
  const clicked = await f.call('click', { ...target, element_ref: snap.elements[0].element_ref });
  assert.equal(clicked.dispatch, 'dispatched_unverified', clicked.error);
  f.raw.apps[0] = { ...app };
  await f.call('press_key', action);
  assert.deepEqual(f.calls, [
    'normal:get_window_state',
    'adminAccess',
    'uac',
    'admin:get_window_state',
    'admin:click',
    'normal:press_key'
  ]);
  await manage(f.d, f.d.get(key), 'enabled', { value: false });
  await assert.rejects(f.call('press_key', action), { code: 'computer_disabled' });
});

test('UAC rejection never reaches Cua or changes into a foreground retry', async () => {
  const f = fixture();
  f.platform.ensureAdmin = async () => {
    fail('uac_cancelled');
  };
  const { window_ref } = (await f.call('list')).apps[0].windows[0];
  const result = await f.call('press_key', { window_ref, key: '7' });
  assert.equal(result.code, 'uac_cancelled');
  assert.equal(result.dispatch, 'not_dispatched');
  assert.deepEqual(f.calls, ['adminAccess']);
});

test('one shell holds distinct Cua sessions, closing a conversation does not terminate the worker', async () => {
  const p = new Platform('unused');
  let closed = 0;
  p.adminDriver = { sessions: new Map(), io: { stop: () => closed++ } };
  const first = p.adminSession(key);
  assert.notEqual(first, p.adminSession(nextKey));
  assert.equal(await p.ensureAdmin(signal), false);
  p.close(key);
  assert.equal(closed, 0);
  assert.notEqual(first, p.adminSession(key));
  p.shutdownAdmin();
  assert.equal(closed, 1);
  assert.equal(p.adminSession(key), null);
});

test('unreferenced keys require observation in the current elevated session', async () => {
  const f = fixture();
  const { window_ref } = (await f.call('list')).apps[0].windows[0];
  const press = () => f.call('press_key', { window_ref, key: '7' });
  assert.equal((await press()).code, 'admin_ready_reobserve');
  const blocked = await press();
  assert.equal(blocked.code, 'admin_ready_reobserve');
  assert.equal(blocked.dispatch, 'not_dispatched');
  assert.equal(blocked.reobserve_required, true);
  assert.ok((await f.call('snapshot', { window_ref })).success);
  f.platform.adminSession = () => 'replacement';
  assert.equal((await press()).code, 'admin_ready_reobserve');
  assert.ok((await f.call('snapshot', { window_ref })).success);
  assert.ok((await press()).success);
  assert.equal(f.calls.filter((v) => v === 'admin:press_key').length, 1);
  assert.equal(f.calls.filter((v) => v === 'uac').length, 1);
});

test('disabling computer use during a pending decision cancels the grant before UAC', async () => {
  const f = fixture();
  const { window_ref } = (await f.call('list')).apps[0].windows[0];
  f.policy.ask = async () => {
    await manage(f.d, f.d.get(key), 'enabled', { value: false });
    return 2;
  };
  const result = await f.call('press_key', { window_ref, key: '7' });
  assert.equal(result.dispatch, 'not_dispatched');
  assert.deepEqual(f.policy.config().grants, []);
  assert.deepEqual(f.calls, []);
});
