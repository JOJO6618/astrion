import assert from 'node:assert/strict';
import path from 'node:path';
import { test } from 'node:test';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Platform, fail } from '../../desktop-electron/src/computer-use/platform.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { selectionRequest } from '../../desktop-electron/src/computer-use/windows-selection.js';

const meta = { workspace: 'lab', conversation: 'one', readonly: false };
const key = identity(meta);
const dir = path.resolve(process.env.TEST_DRIVER_DIR || 'desktop-electron/.cache/computer-use');
const real = process.platform === 'win32';
const mockScript = async (source, signal, step) => {
  const values = [];
  for (const row of JSON.parse(source)) values.push(await step(row));
  return values;
};
async function fixture(options = {}) {
  const platform = new Platform(dir);
  platform.windows = true;
  if (!options.engine) platform.script = mockScript;
  const approvals = [],
    calls = [];
  const policy = new Policy(null, async (app) => {
    approvals.push(app.name);
    return app.name === 'Second' ? 0 : 1;
  });
  policy.data.sessions[key] = { enabled: true };
  const bounds = { x: 0, y: 0, width: 300, height: 300 };
  const apps = ['First', 'Second'].map((name, i) => ({
    name,
    known: true,
    instance: `${i + 20}:aaa:${name}`,
    pid: i + 20,
    path: process.execPath,
    bundle: `${name}.exe`,
    admin_target: !!options.admin
  }));
  const raw = {
    desktop_ready: true,
    screens: [{ id: 1, uuid: 'DISPLAY1', scale: 1, bounds }],
    apps,
    windows: apps.map(({ pid }) => ({ pid, id: pid + 1, onScreen: true, bounds }))
  };
  platform.native = async (op) => {
    if (op === 'status') return { available: true, run_script: true };
    if (op === 'inventory') return structuredClone(raw);
    if (op === 'check_target') return { bounds, unlocked: true };
    throw Error(op);
  };
  const elements = [
    { role: 'Edit', element_token: 'edit' },
    { role: 'Edit', element_token: 'pw', is_password: true }
  ];
  const send = async (k, name, args, signal, before) => {
    await before();
    if (name === 'get_window_state')
      return { data: { pid: args.pid, window_id: args.window_id, elements } };
    assert.equal(name, 'select_text');
    calls.push(structuredClone(args));
    options.after?.(d, policy);
    return {
      data: options.unverified ? {} : { verified: true, location: args.all ? 0 : 2, length: 4 }
    };
  };
  platform.cua = async (...args) => {
    assert.ok(!options.admin);
    return send(...args);
  };
  platform.ensureAdmin = async () => {
    if (platform.adminDriver) return false;
    platform.adminDriver = { sessions: new Map() };
    return true;
  };
  platform.adminCua = async (k, target, ...args) => {
    assert.ok(options.admin);
    assert.equal(target.pid, 20);
    return send(k, ...args);
  };
  const d = new Controller(platform, policy, { update() {} });
  let id = 0;
  const call = (action, args = {}, extra = {}) =>
    d.call({ ...meta, ...extra, id: String(++id), request: { action, arguments: args } });
  const windows = (await call('list')).apps.map((a) => a.windows[0].window_ref);
  const selection = (i = 0) => ({
    action: 'select_text',
    arguments: { window_ref: windows[i], all: true }
  });
  const run = (steps, extra = {}, opts = {}) =>
    call('run_script', { script: JSON.stringify(steps), ...opts }, extra);
  return { approvals, calls, call, policy, selection, run, windows, elements, d };
}

test('selection modes reject ambiguous ranges and support zero-length carets', () => {
  for (const a of [
    {},
    { all: true, text: 'x' },
    { all: true, occurrence: 2 },
    { text: '' },
    { text: 'x', occurrence: 0 },
    { location: -1, length: 2 },
    { length: 1 },
    { text: 'x', x: 3 },
    { all: true, element_ref: null },
    { all: true, target: '' },
    { location: 0, length: 1.2 }
  ])
    assert.throws(() => selectionRequest(a));
  assert.deepEqual(selectionRequest({ location: 3, length: 0 }), { location: 3, length: 0 });
  assert.deepEqual(selectionRequest({ text: '中' }), { text: '中', occurrence: 1 });
});
test('script reuses the first grant, requests the second and stops on denial', async () => {
  const f = await fixture();
  const a = f.selection();
  const result = await f.run([a, a, f.selection(1), a]);
  assert.equal(result.code, 'application_denied');
  assert.equal(result.completed.length, 2);
  assert.equal(f.calls.length, 2);
  assert.deepEqual(f.approvals, ['First', 'Second']);
});
test('readonly, takeover, disabled tool and step limits are enforced inside script', async () => {
  const f = await fixture();
  const a = f.selection();
  assert.equal((await f.run([a], { readonly: true })).code, 'readonly_denied');
  assert.deepEqual(f.approvals, []);
  assert.equal((await f.run([a, a], {}, { max_calls: 1 })).code, 'step_limit');
  assert.equal(f.calls.length, 1);
  for (const code of ['user_in_control', 'computer_disabled']) {
    const g = await fixture({
      after(d, policy) {
        if (code === 'user_in_control') d.desktopHeld = key;
        else policy.data.sessions[key].enabled = false;
      }
    });
    assert.equal((await g.run([g.selection(), g.selection()])).code, code);
    assert.equal(g.calls.length, 1);
  }
});
test('nested runs, native handles and per-step delivery overrides never reach a driver', async () => {
  const f = await fixture();
  const a = f.selection();
  for (const row of [
    { ...a, action: 'run_script' },
    { ...a, action: 'run_steps' },
    { ...a, delivery: 'foreground' },
    { ...a, arguments: { pid: 20 } }
  ])
    assert.equal((await f.run([row])).success, false);
  assert.equal(f.calls.length, 0);
  assert.equal(f.approvals.length, 0);
});
test('password and stale tokens fail, only an exact selection readback verifies', async () => {
  const f = await fixture();
  const window_ref = f.windows[0];
  const snap = await f.call('snapshot', { window_ref });
  const select = (i) =>
    f.call('select_text', { window_ref, element_ref: snap.elements[i].element_ref, text: 'test' });
  assert.equal((await select(1)).code, 'protected_text_field');
  const r = await select(0);
  assert.equal(r.verified, true);
  assert.equal(r.location, 2);
  assert.equal(r.length, 4);
  assert.equal(f.calls[0].element_token, 'edit');
  assert.equal(f.calls[0].astrion_guard.root, 21);
  await f.call('snapshot', { window_ref });
  assert.equal((await select(0)).code, 'stale_element');
  const g = await fixture({ unverified: true });
  assert.equal((await g.run([g.selection()])).code, 'selection_unverified');
});
test('admin selection reobserves, then dispatches just one selection to the scoped driver', async () => {
  const f = await fixture({ admin: true });
  const a = f.selection();
  assert.equal((await f.run([a])).code, 'admin_ready_reobserve');
  assert.equal(f.calls.length, 0);
  const result = await f.run([{ action: 'snapshot', arguments: { window_ref: f.windows[0] } }, a]);
  assert.equal(result.success, true);
  assert.equal(f.calls.length, 1);
  assert.deepEqual(f.approvals, ['First']);
});

test(
  'packaged QuickJS uses only desktop(), including loops and permission denial',
  { skip: !real },
  async () => {
    const f = await fixture({ engine: true });
    const result = await f.call('run_script', {
      script: `const r=[];for(let i=0;i<3;i++)r.push(desktop('status').available);return [r,typeof process,typeof require,typeof fetch,typeof cua,typeof __host,typeof WebSocket]`
    });
    assert.equal(result.success, true, result.error);
    assert.deepEqual(result.value, [[true, true, true], ...Array(6).fill('undefined')]);
    assert.equal(result.completed.length, 3);
    const denied = await f.call('run_script', {
      script: `for(const window_ref of ${JSON.stringify(f.windows)})desktop('select_text',{window_ref,all:true});`
    });
    assert.equal(denied.code, 'application_denied');
    assert.equal(denied.completed.length, 1);
    assert.equal(f.calls.length, 1);
    assert.equal(
      (await f.call('run_script', { script: `desktop('run_steps',{steps:[]})` })).code,
      'invalid_nested_action'
    );
    assert.equal(
      (await f.call('run_script', { script: `desktop('status'); desktop('status')`, max_calls: 1 }))
        .code,
      'step_limit'
    );
    assert.equal(
      (
        await f.call(
          'run_script',
          {
            script: `desktop('select_text',{window_ref:${JSON.stringify(f.windows[0])},all:true})`
          },
          { readonly: true }
        )
      ).code,
      'readonly_denied'
    );
    assert.equal(
      (await f.call('run_script', { script: 'while(true){}', timeout_ms: 200 })).code,
      'cancelled'
    );
    assert.equal((await f.call('run_script', { script: 'return 42;' })).value, 42);
  }
);

test('restricted windows and revocation between script steps enforce live policy', async () => {
  const f = await fixture();
  f.policy.data.scope = 'limited';
  assert.equal((await f.run([f.selection()])).code, 'window_out_of_scope');
  assert.deepEqual(f.approvals, []);
  const g = await fixture({
    after(d, policy) {
      policy.update({ revoke: policy.config().grants[0].id });
      policy.ask = async () => 0;
    }
  });
  const result = await g.run([g.selection(), g.selection()]);
  assert.equal(result.code, 'application_denied');
  assert.equal(result.completed.length, 1);
  assert.equal(g.calls.length, 1);
});

test('a mismatched selection report is never treated as verified', async () => {
  const f = await fixture();
  const r = await f.call('select_text', { window_ref: f.windows[0], location: 1, length: 3 });
  assert.equal(r.code, 'selection_unverified');
  assert.equal(r.reobserve_required, true);
  assert.equal(r.dispatch, 'dispatched_unverified');
});

test('a sole eligible field is targeted by token, multiple fields use the live focus', async () => {
  const f = await fixture();
  assert.ok((await f.run([f.selection()])).success);
  assert.equal(f.calls[0].element_token, undefined);
  f.elements.pop();
  assert.ok((await f.run([f.selection()])).success);
  assert.equal(f.calls[1].element_token, 'edit');
});

test(
  'native QuickJS rejects invalid code, nested authority and oversized requests',
  { skip: !real },
  async () => {
    const f = await fixture({ engine: true });
    const script = (source) => f.call('run_script', { script: source });
    assert.equal((await script('return )')).code, 'script_failed');
    assert.equal((await script('throw new Error("stop");')).code, 'script_failed');
    assert.equal((await script('中'.repeat(22000))).code, 'invalid_script');
    assert.equal((await script('return "a".repeat(600000);')).code, 'script_failed');
    assert.equal((await script('desktop("status",{pid:1});')).code, 'reserved_argument');
    assert.equal((await script('desktop("status",{astrion_guard:{}});')).code, 'reserved_argument');
    assert.deepEqual(f.calls, []);
  }
);

test('elevated and unknown host integrity both prevent script startup', async () => {
  const platform = new Platform('.');
  platform.windows = true;
  for (const status of [{ run_script: false }, {}]) {
    platform.native = async (op) => {
      assert.equal(op, 'status');
      return status;
    };
    await assert.rejects(platform.script('return 42;', new AbortController().signal), {
      code: 'script_requires_standard_user'
    });
  }
});

test('only definite field refusals preserve the Windows selection driver session', async () => {
  const platform = new Platform('.');
  platform.windows = true;
  for (const [code, dispatch, keep] of [
    ['text_not_found', 'not_dispatched', true],
    ['invalid_text_range', 'not_dispatched', true],
    ['text_not_found', undefined, false],
    ['window_changed', 'not_dispatched', false],
    ['user_in_control', 'not_dispatched', false],
    ['selection_unverified', undefined, false],
    ['driver_disconnected', undefined, false]
  ]) {
    let stopped = 0;
    const driver = {
      io: { stop: () => stopped++ },
      async call() {
        fail(code, code, { dispatch });
      }
    };
    platform.drivers.set('session', driver);
    await assert.rejects(platform.cua('session', 'select_text', {}), { code });
    assert.equal(platform.drivers.get('session'), keep ? driver : undefined, code);
    assert.equal(stopped, keep ? 0 : 1, code);
    clearTimeout(driver.idle);
    platform.close('session');
  }
});
