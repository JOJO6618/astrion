import test from 'node:test';
import assert from 'node:assert/strict';
import { Platform, fail } from '../../desktop-electron/src/computer-use/platform.js';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import {
  deliverWindows,
  observeWindows
} from '../../desktop-electron/src/computer-use/windows-delivery.js';

const bounds = { x: 20, y: 10, width: 300, height: 200 };
const w = {
  pid: 123,
  id: 456,
  ref: 'w',
  key: 'key',
  version: 'frame',
  bounds,
  app: { instance: 'pid:time' }
};
const refusal = () => fail('driver_refused', 'refused', { refused: true, retryForeground: true });
function fixture() {
  const abort = new AbortController();
  const s = { key: 'session' };
  const calls = [];
  const inv = { windows: [w] };
  const state = { hit: true, unlocked: true, foreground: true, bounds };
  const policy = { data: { held: {} }, state: () => ({ enabled: true }) };
  const d = {
    policy,
    inventory: async () => inv,
    window: () => inv.windows[0],
    platform: {
      native: async () => state,
      async cua(key, name, args, signal, before) {
        await before();
        calls.push({ name, args });
        if (name === 'get_window_state')
          return { data: { pid: w.pid, window_id: w.id, ...f.tree } };
        if (name === 'bring_to_front') return { data: {} };
        return f.reply(args);
      }
    }
  };
  const c = {
    s,
    delivery: 'background',
    signal: abort.signal,
    verify() {
      if (abort.signal.aborted) fail('cancelled');
      if (f.error) fail(f.error);
    },
    guard() {
      this.verify();
      this.sent = true;
    }
  };
  const f = {
    abort,
    calls,
    d,
    c,
    state,
    inv,
    reply: (args) => (args.delivery_mode === 'background' ? refusal() : { data: {} }),
    send: () => deliverWindows(d, c, w, 'type_text', { pid: w.pid, window_id: w.id, text: 'x' })
  };
  return f;
}
test('only this step escalates and only the original target is used', async () => {
  const f = fixture();
  for (let i = 0; i < 2; i++) assert.equal((await f.send()).delivery, 'foreground');
  assert.deepEqual(
    f.calls.map((x) => x.args.delivery_mode),
    ['background', 'foreground', 'background', 'foreground']
  );
  assert.ok(f.calls.every((x) => x.args.pid === 123 && x.args.window_id === 456));
});
for (const code of [
  'cancelled',
  'user_in_control',
  'application_not_authorized',
  'window_changed',
  'session_locked'
]) {
  test(`stop before second dispatch on ${code}`, async () => {
    const f = fixture();
    f.reply = () => {
      if (code === 'cancelled') f.abort.abort();
      else if (code === 'window_changed') f.inv.windows[0] = { ...w, version: 'new' };
      else if (code === 'session_locked') f.state.unlocked = false;
      else f.error = code;
      refusal();
    };
    await assert.rejects(f.send(), { code });
    assert.equal(f.calls.length, 1);
  });
}
for (const mode of ['background', 'foreground'])
  test(`explicit ${mode} never retries`, async () => {
    const f = fixture();
    f.c.delivery = mode;
    f.c.explicitDelivery = true;
    f.reply = refusal;
    await assert.rejects(f.send(), { code: 'driver_refused' });
    assert.equal(f.calls.length, 1);
  });
for (const code of ['driver_disconnected', 'driver_refused', 'unverifiable'])
  test(`never replay ${code}`, async () => {
    const f = fixture();
    f.reply = () => (code === 'unverifiable' ? { data: { effect: code } } : fail(code));
    if (code === 'unverifiable') assert.equal((await f.send()).verified, false);
    else await assert.rejects(f.send(), { code });
    assert.equal(f.calls.length, 1);
  });
test('foreground scroll refuses if the cover remains', async () => {
  const f = fixture();
  f.state.hit = false;
  f.c.delivery = 'foreground';
  await assert.rejects(
    deliverWindows(f.d, f.c, w, 'scroll', {}, { p: { globalX: 25, globalY: 30 } }),
    { code: 'no_verified_hit' }
  );
  assert.deepEqual(
    f.calls.map((x) => x.name),
    ['bring_to_front']
  );
});
test('read a degraded empty Word tree just once more', async () => {
  const f = fixture();
  f.tree = { degraded: true, elements_complete: false, elements: [] };
  await observeWindows(f.d, f.c, w, {});
  assert.equal(f.calls.length, 2);
  assert.equal(f.calls[1].args.timeout_ms, 7500);
});
test('cold Chrome_WidgetWin_1 tree gets one observation retry', async () => {
  const f = fixture();
  await observeWindows(f.d, f.c, { ...w, class: 'Chrome_WidgetWin_1' }, {});
  assert.equal(f.calls.length, 2);
  assert.equal(f.calls[1].args.timeout_ms, 2500);
});
test('do not publish another HWND snapshot', async () => {
  const f = fixture();
  f.tree = { window_id: 1234 };
  await assert.rejects(observeWindows(f.d, f.c, w, {}), { code: 'snapshot_identity_mismatch' });
});
test('Windows rejects virtual displays, nested scripts and native handles', async () => {
  const policy = new Policy(null, async () => 0);
  const info = { workspace: 'w', conversation: 'c', readonly: false };
  policy.data.sessions[identity(info)] = { enabled: true };
  const d = new Controller({ windows: true }, policy, { update() {} });
  const call = (action, args = {}) =>
    d.call({ ...info, id: 'one', request: { action, arguments: args } });
  const nested = await call('run_steps', {
    steps: [{ action: 'run_script', arguments: { script: 'return 1' } }]
  });
  assert.equal(nested.code, 'invalid_nested_action');
  const virtual = { action: 'virtual_display', arguments: { display_ref: 'screen' } };
  assert.equal((await call(virtual.action, virtual.arguments)).code, 'unsupported_action');
  assert.equal((await call('run_steps', { steps: [virtual] })).code, 'unsupported_action');
  await assert.rejects(call('click', { window_id: 456 }), { code: 'reserved_argument' });
  assert.ok(new Platform('.').host);
});
