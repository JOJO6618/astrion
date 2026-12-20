import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { readFileSync, mkdtempSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import {
  Policy,
  identity,
  actions,
  request,
  point,
  layout,
  fit
} from '../../desktop-electron/src/computer-use/policy.js';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { manage } from '../../desktop-electron/src/computer-use/management.js';
import {
  detachedDisplays,
  recover,
  release
} from '../../desktop-electron/src/computer-use/release.js';
import { localFile } from '../../desktop-electron/src/computer-use/input.js';
const bounds = { x: 0, y: 26, width: 350, height: 220 };
const app = {
  pid: 111,
  instance: 'one',
  bundle: 'org.astrion.synthetic',
  path: '/test.app',
  known: true,
  name: 'Synthetic'
};
const screen = {
  id: 1,
  uuid: 'primary',
  primary: true,
  builtin: true,
  scale: 2,
  bounds: { x: 0, y: 0, width: 1440, height: 900 },
  work: { x: 0, y: 25, width: 1440, height: 875 }
};
const first = { workspace: 'ws', conversation: 'a', readonly: false },
  second = { ...first, conversation: 'b' };
const key = identity(first);
const packet = (action, args = {}) => ({ action, arguments: args });
function setup(ask = async () => 1) {
  const policy = new Policy(null, ask);
  policy.probe(first).enabled = policy.probe(second).enabled = true;
  const inventory = {
    apps: [{ ...app }],
    windows: [{ id: 9, pid: 111, bounds: { ...bounds }, onScreen: true, title: 'Test' }],
    screens: [screen],
    cursor: { x: 20, y: 20 }
  };
  const sent = [];
  const platform = {
    native: async (op, args) => {
      if (op === 'inventory') return structuredClone(inventory);
      if (op === 'inspect') return { minimized: false };
      if (op === 'activate') return { requested: true };
      if (op === 'status') return { accessibility: true };
      if (op === 'pasteboard') return { changeCount: 18 };
      sent.push({ op, args });
      return {};
    },
    close() {},
    cua: async (owner, name, args, signal, guard) => {
      if (name === 'get_window_state')
        return {
          data: {
            observations: [{ value: '42', role: 'AXStaticText' }],
            elements: [
              {
                element_token: 't1',
                label: 'Test',
                frame: { x: 2, y: 40, w: 60, h: 20 },
                actions: ['AXPress']
              }
            ]
          }
        };
      guard?.();
      sent.push({ owner, name, args });
      return { data: { effect: 'confirmed' } };
    }
  };
  const view = { update() {}, pointer() {}, closeDisplay() {}, drag() {}, armStop: () => () => {} };
  const d = new Controller(platform, policy, view);
  const call = (row, info = first) => d.call({ ...info, id: randomUUID(), request: row });
  const get = async (info = first) => {
    const s = d.get(identity(info)),
      inv = await d.inventory(s);
    d.connect(s, inv.windows[0]);
    return { s, w: inv.windows[0] };
  };
  return { d, call, get, policy, view, inventory, sent, platform };
}
test('Skill, Rust and desktop expose exactly the same 30 actions', () => {
  const skill = readFileSync('agentskills/computer-use/SKILL.md', 'utf8');
  const rust = readFileSync('backend-rust/src/runtime/computer_use.rs', 'utf8');
  assert.equal(actions.size, 30);
  assert.deepEqual(new Set([...skill.matchAll(/^\|`(\w+)`\|/gm)].map((m) => m[1])), actions);
  assert.deepEqual(
    new Set(
      [
        ...rust
          .split('const ACTIONS:')[1]
          .split('];')[0]
          .matchAll(/"(\w+)"/g)
      ].map((m) => m[1])
    ),
    actions
  );
  for (const sample of skill.matchAll(/```json\n([\s\S]*?)\n```/g)) request(JSON.parse(sample[1]));
});
test('defaults at creation, existing conversations, single-use draft and workspace isolation', () => {
  const p = new Policy(null);
  assert.equal(p.config().scope, 'full');
  assert(!p.config().animation && !p.config().enabled);
  const t = p.draft('ws', true);
  assert(p.probe({ ...first, draft: t }).enabled);
  assert(!p.probe({ ...second, draft: t }).enabled);
  p.update({ enabled: true });
  assert(!p.probe(second).enabled);
  assert(p.probe({ ...first, workspace: 'other', created: Date.now() / 1000 + 1 }).enabled);
  assert(!p.probe({ ...first, workspace: 'old', created: 1 }).enabled);
});
test('application grants survive reload, remain conversation scoped and can be revoked globally', async () => {
  const root = mkdtempSync(join(tmpdir(), 'cu-policy-'));
  const file = join(root, 'policy.json');
  try {
    let p = new Policy(file, async () => 1);
    await p.permit(key, app);
    p = new Policy(file, async () => 2);
    assert(p.allowed(key, app));
    assert(!p.allowed(identity(second), app));
    assert(!p.allowed(key, { ...app, path: '/other.app' }));
    await p.permit(identity(second), app);
    assert(p.allowed('foreign', app));
    for (const grant of p.config().grants) p.update({ revoke: grant.id });
    assert(!new Policy(file).allowed(key, app));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
test('limited observations include read-only AX text; cross-scope mutation denied before asking', async () => {
  const { call, get, policy, sent } = setup(async () => assert.fail('must not ask'));
  await get();
  policy.update({ scope: 'limited' });
  const result = await call(packet('find', { text: '42' }));
  assert.equal(result.matches.length, 1);
  assert(!result.matches[0].element_ref);
  for (const action of [
    'type',
    'scroll',
    'press_key',
    'click',
    'quit_app',
    'force_quit_app',
    'control_window',
    'set_window_frame',
    'select_text',
    'paste'
  ])
    assert.equal((await call(packet(action))).code, 'window_out_of_scope');
  assert.equal(sent.length, 0);
});
test('process-wide effects reject mixed ownership, even if always authorized', async () => {
  const { d, call, get, policy, inventory, sent } = setup(async () => 2);
  const { w } = await get();
  d.owners.set(w.key, key);
  policy.update({ scope: 'limited' });
  await policy.permit(key, app);
  inventory.windows.push({ ...inventory.windows[0], id: 10 });
  assert((await call(packet('type', { text: 'ok' }))).success);
  for (const row of [
    packet('quit_app'),
    packet('force_quit_app'),
    packet('press_key', { key: 'cmd+q' }),
    packet('invoke_menu', { path: ['File', 'Quit'] })
  ])
    assert.equal((await call(row)).code, 'window_out_of_scope');
  assert.equal(sent.length, 1);
});
test('permission modes, cancelled IDs, invalid fields and management verbs cannot be smuggled', async () => {
  const { d, call, get, policy, sent } = setup();
  await get();
  for (const name of ['giveBack', 'takeover', 'open', 'create', 'record', 'js_reset', 'kill_app'])
    assert.throws(() => request(packet(name)));
  for (const k of ['pid', 'session', 'window_id', 'delivery', 'scope', 'element_token', 'op'])
    assert.throws(() => request(packet('list', { [k]: 123 })));
  assert.equal(
    (await call(packet('type', { text: 'x' }), { ...first, readonly: true })).code,
    'readonly_denied'
  );
  assert.equal(
    (await call(packet('virtual_display', { operation: 'create' }), { ...first, readonly: true }))
      .code,
    'readonly_denied'
  );
  d.cancel('late');
  await assert.rejects(d.call({ ...first, id: 'late', request: packet('snapshot') }), /cancelled/);
  policy.state(key).enabled = false;
  await assert.rejects(call(packet('status')), /computer_disabled/);
  assert.equal(sent.length, 0);
});
test('batch stops with partial completion, steps cannot elevate or nest', async () => {
  const { call, get, policy, sent } = setup();
  await get();
  policy.update({ scope: 'limited' });
  const r = await call(
    packet('run_steps', {
      steps: [packet('status'), packet('type', { text: 'no' }), packet('press_key', { key: 'Tab' })]
    })
  );
  assert.equal(r.completed.length, 1);
  assert.equal(r.remaining, 2);
  assert.equal(r.code, 'window_out_of_scope');
  assert(!sent.length);
  for (const row of [packet('run_script'), { ...packet('click'), delivery: 'foreground' }])
    assert.equal((await call(packet('run_steps', { steps: [row] }))).code, 'invalid_nested_action');
});
test('wait for animation, recheck scope and frame before dispatch; explicit foreground never sticks', async () => {
  const { call, get, view, policy, sent, inventory } = setup();
  await get();
  const { elements } = await call(packet('snapshot'));
  const row = packet('click', { element_ref: elements[0].element_ref });
  view.pointer = () => policy.update({ scope: 'limited' });
  assert.equal((await call(row)).code, 'window_out_of_scope');
  policy.update({ scope: 'full' });
  view.pointer = () => {
    inventory.windows[0].bounds.x += 1;
  };
  assert.equal((await call(row)).code, 'window_changed');
  assert(!sent.length);
  await call({ ...packet('press_key', { key: 'Tab' }), delivery: 'foreground' });
  await call(packet('press_key', { key: 'Tab' }));
  assert.deepEqual(
    sent.map((e) => e.args.delivery_mode),
    ['foreground', 'background']
  );
});
test('takeover fences pending input across conversations until explicit hand-back', async () => {
  const { d, call, get, view, sent } = setup(async () => 2);
  const { s, w } = await get();
  await get(second);
  const ready = Promise.withResolvers();
  view.pointer = (_s, _w, _p, signal) =>
    new Promise((resolve) => {
      signal.addEventListener('abort', resolve);
      ready.resolve();
    });
  const { elements } = await call(packet('snapshot'));
  const pending = call(
    packet('run_steps', {
      steps: [
        packet('click', { element_ref: elements[0].element_ref }),
        packet('type', { text: 'no' })
      ]
    })
  );
  await ready.promise;
  const promise = manage(d, s, 'takeover', { ref: w.ref });
  assert.equal((await pending).code, 'cancelled');
  assert((await promise).activated);
  assert.equal(sent.length, 0);
  assert.equal((await call(packet('type', { text: 'no' }), second)).code, 'user_in_control');
  await manage(d, s, 'giveBack', { ref: w.ref });
  assert((await call(packet('type', { text: 'now' }))).success);
  assert.equal(sent.length, 1);
});
test('declined approval and approval cancellation never deliver', async () => {
  const ready = Promise.withResolvers();
  const { get, call, d, sent, policy } = setup(async (_a, signal) => {
    ready.resolve();
    await new Promise((r) => signal.addEventListener('abort', r));
    return 2;
  });
  const { s, w } = await get();
  const r = call(packet('type', { text: 'x' }));
  await ready.promise;
  await manage(d, s, 'takeover', { ref: w.ref });
  assert.equal((await r).code, 'cancelled');
  assert.equal(policy.config().grants.length, 0);
  await manage(d, s, 'giveBack', { ref: w.ref });
  policy.ask = async () => 0;
  assert.equal((await call(packet('type', { text: 'x' }))).code, 'application_denied');
  assert(!sent.length);
});
test('foreign displays and restarted applications do not inherit references', async () => {
  const { get, d, call, inventory } = setup();
  const { s, w } = await get();
  d.virtual.set(3, {
    uuid: 'screen3',
    owner: identity(second),
    serial: 5,
    close() {
      assert.fail('must not close');
    }
  });
  inventory.screens.push({
    ...screen,
    id: 3,
    uuid: 'screen3',
    serial: 5,
    primary: false,
    builtin: false,
    bounds: { ...screen.bounds, x: -1440 }
  });
  const display = (await d.inventory(s)).screens[1];
  assert.equal(
    (await call(packet('virtual_display', { operation: 'remove', display_ref: display.ref }))).code,
    'display_not_owned'
  );
  inventory.apps[0].instance = 'two';
  assert.equal((await call(packet('connect', { window_ref: w.ref }))).code, 'window_changed');
});
test('negative origin, crop offset and real image scale; reject stale geometry', () => {
  const w = { bounds: { ...bounds, x: -1250 }, version: 'one' };
  const cap = {
    version: 'one',
    width: 200,
    height: 200,
    fullWidth: 700,
    fullHeight: 440,
    x: 100,
    y: 50
  };
  assert.equal(point(w, cap, 100, 10).globalX, -1150);
  assert.equal(point(w, cap, 100, 10).globalY, 56);
  assert.throws(() => point(w, { ...cap, version: 'two' }, 0, 0));
  assert.throws(() => point(w, cap, 200, 0));
  const left = { ...screen, bounds: { ...screen.bounds, x: -1440 } };
  assert.equal(layout([screen, left], { ...bounds, x: -290 })[0], left);
  assert.equal(fit(w.bounds, screen.work).x, 0);
  assert.throws(() => localFile('desktop-electron', '../AGENTS.md'), /path_not_allowed/);
});

// Only the macOS inventory and driver are simulated. Use the actual controller,
// settings recovery, window relocation and post-move verification paths.
async function withDisplay() {
  const env = setup(async () => assert.fail('unexpected application permission request'));
  const { d, inventory, platform, view, get } = env;
  const { s, w } = await get();
  const other = (await get(second)).s;
  view.watchers = new Map([
    ['first', { s }],
    ['second', { s: other }]
  ]);
  view.unwatch = (sender) => view.watchers.delete(sender);
  const closed = [];
  platform.close = (owner) => closed.push(owner);
  const screenAt = (id, x, owner) => {
    const display = {
      ...screen,
      id,
      serial: 100 + id,
      uuid: `uuid-${id}`,
      name: `Test ${id}`,
      primary: false,
      builtin: false,
      bounds: { ...screen.bounds, x },
      work: { ...screen.work, x }
    };
    inventory.screens.push(display);
    d.virtual.set(id, {
      id,
      uuid: display.uuid,
      serial: display.serial,
      owner,
      close() {
        closed.push(id);
        inventory.screens = inventory.screens.filter((row) => row.id !== id);
        d.virtual.delete(id);
      }
    });
    return display;
  };
  const display = screenAt(2, -1440, key);
  const foreign = screenAt(3, 1440, other.key);
  return { ...env, w, other, display, foreign, closed };
}

test('deletion releases only its own empty display, watcher, driver and conversation grants', async () => {
  const { d, view, policy, w, display, foreign, other, closed, sent } = await withDisplay();
  policy.data.grants = [key, other.key, '*'].map((owner) => ({ owner }));
  d.owners.set(w.key, key);
  d.instances.set(app.instance, key);
  await release(d, key);
  assert.deepEqual(closed, [display.id, key]);
  assert.deepEqual([...view.watchers.keys()], ['second']);
  assert.deepEqual([...d.sessions.keys()], [other.key]);
  assert.deepEqual(Object.keys(policy.data.sessions), [other.key]);
  assert.deepEqual(
    policy.data.grants.map((row) => row.owner),
    [other.key, '*']
  );
  assert(!d.owners.has(w.key) && !d.instances.has(app.instance));
  assert.equal(d.virtual.get(foreign.id).owner, other.key);
  assert.deepEqual(await detachedDisplays(d), []);
  await assert.rejects(recover(d, foreign.uuid), /display_changed/);
  assert.equal(sent.length, 0);
});

test('taken window blocks automatic display removal even when the conversation owned it', async () => {
  const { d, inventory, policy, w, display, sent, closed } = await withDisplay();
  inventory.windows[0].bounds.x = -1200;
  d.owners.set(w.key, key);
  policy.data.held[w.key] = key;
  await release(d, key);
  assert.deepEqual(closed, [key]);
  assert.equal(sent.length, 0);
  assert.equal(policy.data.held[w.key], key);
  assert.deepEqual(await detachedDisplays(d), [{ id: display.uuid, name: display.name, count: 1 }]);
  for (const op of ['recover', 'release', 'decide']) assert.throws(() => request(packet(op)));
});

test('unknown window stays put until explicit recovery, failed move keeps the screen recoverable', async () => {
  const { d, inventory, platform, display, sent, closed } = await withDisplay();
  inventory.windows[0].bounds.x = -1200;
  await release(d, key);
  assert.equal(sent.length, 0);
  assert.equal(d.virtual.get(display.id).detached, true);
  // A successful dispatch without an actual move must not remove the screen.
  await assert.rejects(recover(d, display.uuid), /窗口没有到达目标屏幕/);
  assert.deepEqual(closed, [key]);
  assert.equal((await detachedDisplays(d))[0].count, 1);
  const send = platform.cua;
  platform.cua = async (...args) => {
    assert.equal(args[1], 'set_window_frame');
    const response = await send(...args);
    const { x, y, width, height } = args[2];
    inventory.windows[0].bounds = { x, y, width, height };
    return response;
  };
  await recover(d, display.uuid);
  assert.equal(layout(inventory.screens, inventory.windows[0].bounds)[0].uuid, screen.uuid);
  assert.deepEqual(closed, [key, display.id, key]);
  assert.deepEqual(await detachedDisplays(d), []);
  assert(!d.sessions.has(key));
  assert(!d.policy.data.sessions[key]);
});

test('reused display numbers never list or recover an unrelated screen', async () => {
  const { d, inventory, display, closed, sent } = await withDisplay();
  inventory.windows[0].bounds.x = -1200;
  await release(d, key);
  const { uuid, serial } = display;
  for (const replacement of [
    { uuid: 'replaced', serial },
    { uuid, serial: serial + 1 }
  ]) {
    Object.assign(display, replacement);
    assert.deepEqual(await detachedDisplays(d), []);
    await assert.rejects(recover(d, uuid), /display_changed/);
  }
  assert.deepEqual(closed, [key]);
  assert.equal(sent.length, 0);
});

// No system pasteboard. Only the in-memory counter changes in these tests.
test('clipboard writes in both scopes and targeted paste use the shared dispatch policy', async () => {
  const { d, call, get, policy, platform, sent } = setup();
  const { w } = await get();
  const native = platform.native;
  const send = platform.cua;
  let changeCount = 10;
  platform.native = async (op, ...args) =>
    op === 'pasteboard' ? { changeCount } : native(op, ...args);
  platform.cua = async (...args) => {
    const result = await send(...args);
    if (args[1] === 'clipboard_write') changeCount++;
    return result;
  };
  d.owners.set(w.key, key);
  for (const scope of ['full', 'limited']) {
    policy.update({ scope });
    const write = await call(packet('clipboard_write', { text: '测试' }));
    assert(write.verified && write.changeCount === changeCount);
    assert((await call(packet('paste'))).success);
    assert.deepEqual(sent.at(-1).args.keys, ['cmd', 'v']);
    assert.equal(sent.at(-1).args.window_id, w.id);
    assert.equal(sent.at(-1).args.delivery_mode, 'background');
  }
  assert.deepEqual(
    sent.map((r) => r.name),
    ['clipboard_write', 'hotkey', 'clipboard_write', 'hotkey']
  );
  assert.equal((await call(packet('paste', { text: '合成文本' }))).success, true);
  assert.equal(changeCount, 13);
  assert.deepEqual(
    sent.slice(-2).map((r) => r.name),
    ['clipboard_write', 'hotkey']
  );
});

test('read-only writes and a changed clipboard before paste never send a shortcut', async () => {
  const { call, get, platform, sent } = setup();
  await get();
  const native = platform.native;
  let changeCount = 0;
  platform.native = async (op, ...args) =>
    op === 'pasteboard' ? { changeCount: ++changeCount } : native(op, ...args);
  const write = await call(packet('clipboard_write', { text: '测试' }), {
    ...first,
    readonly: true
  });
  assert.equal(write.code, 'readonly_denied');
  assert.equal(changeCount, 0);
  assert.equal((await call(packet('paste'))).code, 'clipboard_changed');
  assert.equal(sent.length, 0);
});
