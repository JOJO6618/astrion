// Real Controller and embedded driver, in-memory policy for the synthetic app only.
import { randomUUID } from 'node:crypto';
import { createInterface } from 'node:readline';
import { resolve } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import assert from 'node:assert/strict';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
import { focusKey } from '../../desktop-electron/src/computer-use/menu-focus.js';

const platform = new Platform(resolve(process.argv[2] || 'desktop-electron/.cache/computer-use'));
const info = { workspace: 'synthetic', conversation: randomUUID(), readonly: false };
const key = identity(info);
const fixture = 'org.astrion.test.MenuLab';
const policy = new Policy(null, async (app) => (app.bundle === fixture ? 1 : 0));
policy.probe(info).enabled = true;
const desktop = new Controller(platform, policy, { update() {}, pointer() {}, closeDisplay() {} });
const s = desktop.get(key);
const call = (action, args) =>
  desktop.call({ ...info, id: randomUUID(), request: { action, arguments: args } });
const checked = async (action, args) => {
  const result = await call(action, args);
  if (!result.success) throw Error(result.code);
  return result;
};
const print = (v) => process.stdout.write(JSON.stringify(v) + '\n');
let feedback, before, target, display, driver;
const config = {
  pull: ['Pull417', 'AXMenuButton'],
  popup: ['Popup417', 'AXPopUpButton'],
  nested: ['Nested417', 'AXButton'],
  toolbar: ['Toolbar417', 'AXButton'],
  plain: ['Button417', 'AXButton'],
  bar: ['Lab417', 'AXMenuBarItem'],
  editor: ['Editor417', 'AXTextArea']
};

async function prepare(row) {
  const inv = await desktop.inventory(s);
  const windows = inv.windows.filter(
    (w) =>
      w.pid === row.pid &&
      w.id === row.window &&
      w.title === 'Matrix417 Native' &&
      w.app.bundle === fixture &&
      !w.app.front &&
      w.onScreen
  );
  assert.equal(windows.length, 1);
  const w = windows[0];
  assert.equal(w.screen?.id, display.id);
  assert.equal(w.screen.owner, key);
  const [name, method] = row.case.split('.');
  const [label, role] = config[name];
  assert(['ax', 'point', 'right', 'invoke'].includes(method));
  const image = method === 'point' || method === 'right';
  const snap = await checked('connect', {
    window_ref: w.ref,
    snapshot: true,
    include_screenshot: image
  });
  const candidates = snap.elements.filter(
    (e) => e.role === role && [e.title, e.label, e.name, e.description].includes(label)
  );
  const args = { window_ref: w.ref };
  if (method === 'invoke') {
    assert.equal(name, 'bar');
    args.path = ['Lab417', 'Select417'];
  } else {
    assert.equal(candidates.length, 1);
    const e = candidates[0];
    if (!image) {
      assert(e.element_ref);
      args.element_ref = e.element_ref;
    } else {
      const f = e.frame;
      args.capture_ref = snap.image.capture_ref;
      args.x = Math.floor(((f.x + f.w / 2 - w.bounds.x) * snap.image.width) / w.bounds.width);
      args.y = Math.floor(((f.y + f.h / 2 - w.bounds.y) * snap.image.height) / w.bounds.height);
      assert(
        f.w > 7 &&
          args.x > 0 &&
          args.y > 0 &&
          args.x < snap.image.width &&
          args.y < snap.image.height
      );
      args.button = method === 'right' ? 'right' : 'left';
    }
  }
  target = { args, w };
  return { ready: true };
}

async function act(row) {
  assert(target);
  const { args, w } = target;
  target = null;
  const inv = await desktop.inventory(s);
  const live = desktop.window(s, inv, w.ref);
  assert.equal(live.version, w.version);
  assert.equal(live.screen.id, display.id);
  assert.equal(live.app.front, false);
  assert(
    inv.windows.some(
      (v) =>
        v.pid === row.frontPid &&
        v.id === row.frontWindow &&
        v.onScreen &&
        v.app.front &&
        v.app.bundle === fixture &&
        v.screen?.id !== display.id
    )
  );
  feedback = undefined;
  const result = await call(args.path ? 'invoke_menu' : 'click', args);
  assert.equal(platform.drivers.get(key), driver);
  return {
    success: result.success,
    code: result.code,
    reason: result.driver_code,
    dispatch: result.dispatch,
    ...feedback,
    reobserve: result.reobserve_required,
    refs: s.elements.size,
    capture: Boolean(s.capture),
    captures: [...s.captures.values()].filter((cap) => cap.window === w.key).length
  };
}

async function create() {
  await checked('virtual_display', { operation: 'create', name: 'Astrion Menu Regression' });
  display = [...desktop.virtual.values()][0];
  assert.equal(display.owner, key);
  return { screen: display.id };
}

async function close() {
  if (!display) return;
  const state = await desktop.inventory(s);
  assert(!state.windows.some((w) => w.onScreen && w.on.some((d) => d.id === display.id)));
  await display.close();
  display = null;
  for (let n = 0; n < 30; n++) {
    const after = (await platform.native('inventory')).screens.map((d) => d.id).sort();
    if (JSON.stringify(before) === JSON.stringify(after)) return;
    await wait(100);
  }
  throw Error('display_cleanup_failed');
}

async function handle(row) {
  if (row.op === 'prepare') return prepare(row);
  if (row.op === 'act') return act(row);
  if (row.op !== 'recreate') throw Error('unknown_test_operation');
  const old = display;
  await close();
  const next = await create();
  assert(old.serial !== display.serial && old.uuid !== display.uuid);
  assert.equal(platform.drivers.get(key), driver);
  return { ...next, changed: true };
}

try {
  before = (await platform.native('inventory')).screens.map((d) => d.id).sort();
  await platform.cua(key, 'check_permissions', { prompt: false });
  driver = platform.drivers.get(key);
  // Read the metadata even for refusal results. Forward the unmodified RPC once.
  const rpc = driver.rpc.bind(driver);
  driver.rpc = async (method, params, signal) => {
    const result = await rpc(method, params, signal);
    if (method === 'tools/call' && ['click', 'invoke_menu'].includes(params.name)) {
      const binding = params._meta?.[focusKey];
      feedback = { bound: Boolean(binding), focus: result._meta?.[focusKey] };
      if (binding) assert(binding.uuid === display.uuid && binding.serial === display.serial);
    }
    return result;
  };
  print(await create());
  for await (const line of createInterface({ input: process.stdin })) {
    const row = JSON.parse(line);
    if (row.op === 'quit') break;
    try {
      print(await handle(row));
    } catch (error) {
      // Keep the lease alive until Python has closed the fixture.
      print({
        error: error.code || error.message,
        at: error.stack
          ?.split('\n')
          .find((v) => v.includes('product.mjs:'))
          ?.split('product.mjs:')
          .pop()
      });
    }
  }
} finally {
  platform.close(key);
  await close();
}
