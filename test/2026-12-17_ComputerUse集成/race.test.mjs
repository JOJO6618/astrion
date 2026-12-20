import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { release } from '../../desktop-electron/src/computer-use/release.js';

// No OS calls. Vary the inventory between reads and the pasteboard counter
// independently of a driver's response to a successful RPC.
function setup() {
  const info = { workspace: 'test', conversation: 'deleting', readonly: false };
  const key = identity(info);
  const policy = new Policy(null, async () => 1);
  policy.probe(info).enabled = true;
  const app = {
    pid: 1234567,
    instance: 'test-app',
    name: 'Test',
    known: true,
    bundle: 'org.astrion.test.synthetic',
    path: '/synthetic.app'
  };
  const window = {
    pid: app.pid,
    id: 40,
    onScreen: true,
    title: 'Synthetic',
    bounds: { x: -1000, y: 90, width: 340, height: 200 }
  };
  const windowKey = JSON.stringify([app.instance, window.id]);
  const screen = (id, x) => ({
    id,
    uuid: `display-${id}`,
    serial: id + 1,
    scale: 2,
    builtin: id === 1,
    primary: id === 1,
    bounds: { x, y: 0, width: 1280, height: 800 },
    work: { x, y: 25, width: 1280, height: 775 }
  });
  const physical = screen(1, 0),
    virtual = screen(2, -1280);
  const inventory = { apps: [app], windows: [window], screens: [physical, virtual] };
  const sent = [];
  const hooks = {};
  let reads = 0;
  const platform = {
    close() {},
    async native(op) {
      if (op === 'pasteboard') return { changeCount: 9 };
      if (op === 'inventory') {
        hooks.onRead?.(++reads);
        return structuredClone(inventory);
      }
      assert.equal(op, 'inspect');
      hooks.onInspect?.();
      return { minimized: false };
    },
    async cua(owner, name, args, signal, guard) {
      guard();
      sent.push(name);
      if (name === 'set_window_frame') {
        const { x, y, width, height } = args;
        window.bounds = { x, y, width, height };
      }
      return { data: { effect: 'unverifiable' } };
    }
  };
  const controller = new Controller(platform, policy, {
    update() {},
    watchers: new Map(),
    closeDisplay() {}
  });
  const s = controller.get(key);
  controller.virtual.set(2, {
    ...virtual,
    owner: key,
    close() {
      sent.push('close');
      inventory.screens = [physical];
      controller.virtual.delete(2);
    }
  });
  const call = (action, args) =>
    controller.call({
      ...info,
      id: randomUUID(),
      request: { action, arguments: args }
    });
  return { controller, s, key, policy, hooks, inventory, window, windowKey, sent, call };
}

test('paste never sends Command-V when the requested replacement did not change the board', async () => {
  const { controller, s, call, sent } = setup();
  controller.connect(s, (await controller.inventory(s)).windows[0]);
  const result = await call('paste', { text: 'synthetic' });
  assert.deepEqual(sent, ['clipboard_write']);
  assert.equal(result.code, 'clipboard_write_unverified');
  assert.equal(result.dispatch, 'dispatched_unverified');
});

test('an unconfirmed clipboard replacement stops a batch before a separate paste', async () => {
  const { controller, s, call, sent } = setup();
  controller.connect(s, (await controller.inventory(s)).windows[0]);
  const result = await call('run_steps', {
    steps: [
      { action: 'clipboard_write', arguments: { text: 'synthetic' } },
      { action: 'paste', arguments: {} }
    ]
  });
  assert.deepEqual(sent, ['clipboard_write']);
  assert.equal(result.code, 'clipboard_write_unverified');
  assert.equal(result.completed.length, 0);
});

test('a newly arrived, unowned window prevents automatic removal without being moved', async () => {
  const { controller, key, hooks, inventory, window, sent } = setup();
  inventory.windows = [];
  hooks.onRead = (n) => {
    if (n === 2) inventory.windows.push(window);
  };
  await release(controller, key);
  assert.deepEqual(sent, []);
  assert.equal(controller.virtual.get(2)?.detached, true);
});

test('user takeover during window inspection wins over an automatic return', async () => {
  const { controller, key, policy, windowKey, hooks, sent } = setup();
  controller.owners.set(windowKey, key);
  hooks.onInspect = () => {
    policy.data.held[windowKey] = key;
  };
  await release(controller, key);
  assert.deepEqual(sent, []);
  assert.equal(controller.virtual.get(2)?.detached, true);
});

test('owned windows still return before the conversation display is closed', async () => {
  const { controller, key, windowKey, sent, window } = setup();
  controller.owners.set(windowKey, key);
  await release(controller, key);
  assert.deepEqual(sent, ['set_window_frame', 'close']);
  assert(window.bounds.x >= 0);
  assert(!controller.virtual.has(2));
});

test('a verified transfer returns a pre-existing window to its exact bounds without claiming it', async () => {
  const { controller, key, s, window, windowKey, call, sent } = setup();
  window.bounds.x = 115;
  const original = { ...window.bounds };
  controller.connect(s, (await controller.inventory(s)).windows[0]);
  const moved = await call('control_window', {
    operation: 'move_to_display',
    target_display: 'virtual'
  });
  assert(moved.display_verified);
  assert.equal(controller.original.get(windowKey).movedBy, key);
  assert.equal(controller.owners.has(windowKey), false);
  await release(controller, key);
  assert.deepEqual(sent, ['set_window_frame', 'set_window_frame', 'close']);
  assert.deepEqual(window.bounds, original);
  assert.equal(controller.original.has(windowKey), false);
});

test('a failed transfer cannot authorize automatic movement after a manual relocation', async () => {
  const { controller, key, s, window, windowKey, call, sent } = setup();
  window.bounds.x = 115;
  controller.connect(s, (await controller.inventory(s)).windows[0]);
  const driver = controller.platform.cua;
  controller.platform.cua = async (_owner, _name, _args, _signal, guard) => {
    guard();
    return { data: { effect: 'unverifiable' } };
  };
  const moved = await call('control_window', {
    operation: 'move_to_display',
    target_display: 'virtual'
  });
  assert.equal(moved.code, 'move_unverified');
  assert.equal(controller.original.has(windowKey), false);
  controller.platform.cua = driver;
  window.bounds.x = -1000;
  await release(controller, key);
  assert.deepEqual(sent, []);
  assert(controller.virtual.get(2)?.detached);
});

test('another conversation’s saved position does not grant automatic return authority', async () => {
  const { controller, key, windowKey, sent } = setup();
  controller.original.set(windowKey, {
    movedBy: identity({ workspace: 'test', conversation: 'other' }),
    uuid: 'display-1',
    bounds: { x: 50, y: 60, width: 340, height: 200 }
  });
  await release(controller, key);
  assert.deepEqual(sent, []);
  assert(controller.virtual.get(2)?.detached);
});
