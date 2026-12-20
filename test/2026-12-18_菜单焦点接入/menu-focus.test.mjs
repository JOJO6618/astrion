import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { fail } from '../../desktop-electron/src/computer-use/platform.js';
import { menuBinding, menuFailure } from '../../desktop-electron/src/computer-use/menu-focus.js';

async function setup() {
  const info = { workspace: 'test', conversation: randomUUID(), readonly: false };
  const key = identity(info);
  const policy = new Policy(null, async () => 1);
  policy.probe(info).enabled = true;
  const app = {
    bundle: 'org.astrion.synthetic',
    path: '/test.app',
    known: true,
    instance: 'i1',
    pid: 11
  };
  const raw = {
    id: 99,
    pid: 11,
    title: 'fixture',
    onScreen: true,
    bounds: { x: -900, y: 10, width: 400, height: 300 }
  };
  const screen = {
    id: 7,
    serial: 13,
    vendor: 0x4153,
    uuid: randomUUID(),
    scale: 2,
    primary: false,
    builtin: false,
    bounds: { x: -1024, y: 0, width: 1024, height: 768 }
  };
  const lease = {
    ...screen,
    owner: key,
    child: { exitCode: null, signalCode: null, stdin: { writableEnded: false } }
  };
  const api = {
    sends: [],
    native: async (op) => {
      if (op === 'check_app') return { verified: true };
      assert.equal(op, 'inventory');
      return structuredClone({ windows: [raw], apps: [app], screens: [screen] });
    },
    async cua(owner, name, args, signal, before) {
      assert.equal(owner, key);
      this.before?.();
      const binding = before?.();
      this.sends.push({ binding, name, args });
      if (this.failure) fail('driver_refused', 'fixture', menuFailure(name, this.failure));
      return { data: { effect: 'confirmed' } };
    },
    async script(source, signal, run) {
      return run(JSON.parse(source));
    }
  };
  const desktop = new Controller(api, policy, { update() {}, pointer() {}, armStop: () => () => {} });
  desktop.virtual.set(screen.id, lease);
  const s = desktop.get(key);
  const [w] = (await desktop.inventory(s)).windows;
  desktop.connect(s, w);
  s.elements.set('e', { token: 't', version: w.version, role: 'AXButton', actions: ['AXPress'] });
  s.captures.set('cap', { window: w.key });
  const click = { action: 'click', arguments: { element_ref: 'e' } };
  const call = (request = click) => desktop.call({ ...info, id: randomUUID(), request });
  return { info, key, w, screen, lease, api, desktop, s, call, click, policy };
}

test('only a live owned display bound to the current window can carry a focus hint', async () => {
  const { desktop, s, w, lease } = await setup();
  const c = { s, delivery: 'background' };
  const bind = (window = w) => menuBinding(desktop, c, window, 'click');
  assert.deepEqual(bind(), { window: 99, pid: 11, display: 7, serial: 13, uuid: lease.uuid });
  for (const update of [
    { kind: 'physical' },
    { kind: 'unknown' },
    { serial: 14 },
    { owner: 'other' },
    { uuid: randomUUID() },
    { primary: true },
    { builtin: true },
    { vendor: 9 }
  ]) {
    assert.equal(bind({ ...w, screen: { ...w.screen, ...update } }), undefined);
  }
  assert.equal(bind({ ...w, on: [w.screen, {}] }), undefined);
  assert.equal(bind({ ...w, bounds: { ...w.bounds, x: -5 } }), undefined);
  assert.equal(bind({ ...w, onScreen: false }), undefined);
  assert.equal(bind({ ...w, app: { ...w.app, front: true } }), undefined);
  assert.equal(menuBinding(desktop, { ...c, delivery: 'foreground' }, w, 'click'), undefined);
  assert.equal(menuBinding(desktop, c, w, 'type_text'), undefined);
  for (const state of [
    { exitCode: 0 },
    { signalCode: 'SIGTERM' },
    { killed: true },
    { stdin: { writableEnded: true } }
  ]) {
    desktop.virtual.set(7, { ...lease, child: { ...lease.child, ...state } });
    assert.equal(bind(), undefined);
  }
});

test('single, steps and script use host identity even if arguments contain unrelated metadata', async () => {
  const { call, click, api, screen } = await setup();
  const forged = {
    ...click,
    arguments: { ...click.arguments, _meta: { uuid: 'fake' }, serial: 47 }
  };
  for (const row of [
    forged,
    { action: 'run_steps', arguments: { steps: [click] } },
    { action: 'run_script', arguments: { script: JSON.stringify(click) } },
    { action: 'perform_action', arguments: { element_ref: 'e', action: 'AXPress' } }
  ]) {
    const r = await call(row);
    assert.equal(r.success, true, r.error);
    assert.equal(api.sends.at(-1).binding.uuid, screen.uuid);
    assert.equal(api.sends.at(-1).args._meta, undefined);
    assert.equal(api.sends.at(-1).args.serial, undefined);
  }
  assert.equal((await call({ ...click, delivery: 'foreground' })).success, true);
  assert.equal(api.sends.at(-1).binding, undefined);
  assert.equal((await call()).success, true);
  assert.equal(api.sends.at(-1).binding.serial, 13);
});

test('a revoked display, user takeover and a new conversation cannot reuse old evidence', async () => {
  const { api, desktop, s, call, w, policy, lease } = await setup();
  api.before = () => desktop.virtual.delete(7);
  assert.equal((await call()).success, true);
  assert.equal(api.sends[0].binding, undefined);
  desktop.virtual.set(7, lease);
  assert.equal(
    menuBinding(desktop, { s: { ...s, key: 'another' }, delivery: 'background' }, w, 'click'),
    undefined
  );
  api.before = () => {
    policy.data.held[w.key] = true;
  };
  const stopped = await call();
  assert.equal(stopped.code, 'user_in_control');
  assert.equal(stopped.dispatch, 'not_dispatched');
  assert.equal(api.sends.length, 1);
});

for (const code of ['target_occluded', 'tool_invocation_failed']) {
  test(`${code} invalidates old refs and stops the batch without replaying a click`, async () => {
    const { api, s, call, click } = await setup();
    api.failure = { code, effect: 'refused' };
    const result = await call({ action: 'run_steps', arguments: { steps: [click, click] } });
    assert.equal(result.success, false);
    assert.equal(result.dispatch, 'dispatched_unverified');
    assert.equal(result.driver_code, code);
    assert.equal(result.menu_may_be_open, true);
    assert.equal(result.reobserve_required, true);
    assert.equal(result.completed.length, 0);
    assert.equal(s.captures.size, 0);
    assert.equal((await call()).code, 'stale_element');
    assert.equal(api.sends.length, 1);
  });
}

test('known preflight refusals stay separate from uncertain menu outcomes', async () => {
  const { api, call } = await setup();
  api.failure = { code: 'background_unavailable', reason: 'popup_menu_would_raise_window' };
  const result = await call();
  assert.equal(result.dispatch, 'not_dispatched');
  assert.equal(result.menu_may_be_open, undefined);
  assert.equal(menuFailure('type_text', { code: 'target_occluded' }), undefined);
  assert.equal(menuFailure('click', { code: 'other_error' }), undefined);
});

test('production bundle contains no experimental menu exceptions or global display binding', () => {
  const load = (name) => readFileSync('desktop-electron/native/computer-use/cua/' + name, 'utf8');
  const text = ['astrion_focus.rs', 'dedicated.rs', 'driver.patch'].map(load).join('\n');
  assert.doesNotMatch(
    text,
    /CUA_LAB_|Matrix417|fixture_popup|settle_context_click|tools\/menu_raise\.rs/
  );
  assert.match(text, /astrionMenuFocus/);
  assert.match(text, /parking::uuid/);
  assert.match(text, /CURRENT\.scope/);
});

test('conflicting inventory and disconnected display pipes fail closed for fast release', async () => {
  const { desktop, s, w, lease } = await setup();
  const bind = (window) => menuBinding(desktop, { s, delivery: 'background' }, window, 'click');
  assert.equal(bind({ ...w, app: { ...w.app, pid: w.pid + 1 } }), undefined);
  assert.equal(bind({ ...w, on: [{ ...w.screen, id: w.screen.id + 1 }] }), undefined);
  for (const stdin of [null, { destroyed: true }]) {
    desktop.virtual.set(lease.id, { ...lease, child: { ...lease.child, stdin } });
    assert.equal(bind(w), undefined);
  }
});

test('uncertain AX actions also expire coordinates and stop script execution', async () => {
  const { api, s, call } = await setup();
  api.failure = { reason: 'unspecified', refusal: { code: 'tool_invocation_failed' } };
  const step = { action: 'perform_action', arguments: { element_ref: 'e', action: 'AXPress' } };
  const result = await call({ action: 'run_script', arguments: { script: JSON.stringify(step) } });
  assert.equal(result.driver_code, 'tool_invocation_failed');
  assert.equal(result.reobserve_required, true);
  assert.equal(result.completed.length, 0);
  assert.equal(s.elements.size, 0);
  assert.equal(
    (await call({ action: 'click', arguments: { x: 2, y: 3, capture_ref: 'cap' } })).code,
    'expired_capture'
  );
  assert.equal(api.sends.length, 1);
});

test('preflight details take precedence over the generic driver envelope', () => {
  for (const reason of [
    'user_busy',
    'select_menu_would_raise_window',
    'context_menu_would_raise_window'
  ]) {
    assert.deepEqual(menuFailure('click', { reason, code: 'tool_invocation_failed' }), {
      driver_code: reason,
      dispatch: 'not_dispatched'
    });
  }
});
