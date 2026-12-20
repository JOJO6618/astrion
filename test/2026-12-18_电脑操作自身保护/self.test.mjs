import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { EventEmitter } from 'node:events';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { FloatingPreview } from '../../desktop-electron/src/computer-use/floating-preview.js';
import { release } from '../../desktop-electron/src/computer-use/release.js';

const info = { workspace: 'fixture', conversation: 'guard', readonly: false };
const key = identity(info);
const command = (action, args = {}) => ({ action, arguments: args });
const png =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=';
const privateApps = [
  { bundle: 'com.astrion.desktop', pid: process.pid },
  { bundle: 'com.astrion.desktop.helper.renderer', ownedByHost: true },
  { bundle: 'org.vendor.nested', ownedByHost: true }
];

function setup() {
  const effects = [];
  const apps = [{ bundle: 'com.astrion.computeruse' }, ...privateApps].map((app, i) => ({
    name: 'Astrion',
    pid: process.pid + i + 10,
    path: `/fixture/${i}.app`,
    instance: `pid-${i}`,
    known: true,
    hidden: false,
    front: i > 0,
    ...app
  }));
  const bounds = { x: 0, y: 0, width: 1000, height: 720 };
  const screen = {
    id: 90,
    uuid: 'fixture-display',
    serial: 42,
    bounds,
    work: bounds,
    scale: 1,
    builtin: true
  };
  const windows = apps.map(({ pid }, i) => ({
    pid,
    id: i + 1,
    title: i ? `hidden-${i}` : 'notes',
    onScreen: true,
    bounds: { x: 10, y: 10, width: 400, height: 300 }
  }));
  const platform = {
    async native(op, args) {
      if (op === 'inventory') return structuredClone({ apps, windows, screens: [screen] });
      if (op === 'status') return {};
      if (op === 'resolve') return apps.find((a) => a.bundle === args.bundle);
      effects.push(op);
      if (op === 'capture') return { png };
      if (op === 'recognize') return { regions: [] };
      return {};
    },
    async cua(_, name, args, signal, guard) {
      guard?.();
      effects.push(name);
      return {
        data: {
          pid: args.pid,
          window_id: args.window_id,
          effect: 'confirmed',
          elements: [{ role: 'AXButton', label: 'public', element_token: 'button' }]
        },
        png: args.include_screenshot ? png : undefined
      };
    },
    async script(steps, signal, run) {
      for (const step of JSON.parse(steps)) await run(step);
    },
    stream() {
      effects.push('stream');
      return () => {};
    },
    close() {},
    async drag() {
      effects.push('drag');
    }
  };
  const policy = new Policy(null, async () => {
    effects.push('ask');
    return 2;
  });
  policy.data.sessions[key] = { enabled: true, pip: true };
  policy.update({ scope: 'full' });
  for (const app of apps)
    policy.data.grants.push({ owner: '*', target: JSON.stringify([app.bundle, app.path]) });
  const desktop = new Controller(platform, policy, {
    watchers: new Map(),
    update() {},
    closeDisplay() {},
    pointer() {
      effects.push('pointer');
    }
  });
  const session = desktop.get(key);
  const call = (action, args, delivery = 'background') =>
    desktop.call({ ...info, id: randomUUID(), request: { ...command(action, args), delivery } });
  return {
    apps,
    effects,
    platform,
    policy,
    desktop,
    session,
    screen,
    call,
    inventory: () => desktop.inventory(session)
  };
}

function rejected(result) {
  assert.equal(result.success, false, JSON.stringify(result));
  assert.equal(result.code, 'self_window', JSON.stringify(result));
  assert.equal(result.dispatch, 'not_dispatched');
}

test('only application existence is public, and title/visibility filters cannot be used as an oracle', async () => {
  const f = setup();
  const inv = await f.inventory();
  for (const filter of [{}, { title: 'hidden-1' }, { title: 'absent', visible_only: true }]) {
    const listed = await f.call('list', filter);
    assert.equal(listed.success, true);
    assert.equal(listed.apps.length, inv.apps.length);
    for (const app of inv.apps.slice(1)) {
      assert.deepEqual(
        listed.apps.find((a) => a.bundle_id === app.bundle),
        { name: app.name, bundle_id: app.bundle, windows: [] }
      );
    }
    const encoded = JSON.stringify(listed);
    for (const w of inv.windows.slice(1))
      for (const value of [w.ref, w.title, w.app.ref]) assert.ok(!encoded.includes(value));
  }
  for (const w of inv.windows.slice(1)) {
    const result = await f.call('wait_for', { title: w.title, timeout_ms: 0 });
    assert.equal(result.condition, 'not_satisfied');
    assert.deepEqual(result.matches, []);
  }
  assert.deepEqual(f.effects, []);
});

test('all protected identities refuse stale references, old permissions, launch and exit before dispatch', async () => {
  const f = setup();
  const { windows } = await f.inventory();
  for (const w of windows.slice(1)) {
    for (const action of [
      'connect',
      'snapshot',
      'take_screenshot',
      'find',
      'wait_for',
      'click',
      'press_key',
      'type',
      'invoke_menu',
      'drag',
      'move_pointer',
      'scroll',
      'set_value',
      'paste',
      'select_text',
      'control_window',
      'set_window_frame'
    ]) {
      rejected(await f.call(action, { window_ref: w.ref, operation: 'activate', text: 'x' }));
    }
    for (const action of ['quit_app', 'force_quit_app'])
      rejected(await f.call(action, { app_ref: w.app.ref }));
    rejected(await f.call('launch_app', { bundle_id: w.app.bundle }));
  }
  assert.deepEqual(f.effects, []);
});

test('same-name external application can be observed and controlled, but cannot drag onto Astrion', async () => {
  const f = setup();
  const [other, self] = (await f.inventory()).windows;
  const target = { window_ref: other.ref };
  assert.equal((await f.call('connect', target)).success, true);
  const shot = await f.call('take_screenshot', target);
  assert.ok(shot.image.capture_ref);
  assert.equal((await f.call('find', { ...target, text: 'public' })).matches.length, 1);
  assert.equal((await f.call('type', { ...target, text: 'hello' })).success, true);
  assert.ok(f.effects.includes('type_text'));
  f.effects.length = 0;
  rejected(
    await f.call(
      'drag',
      {
        ...target,
        capture_ref: shot.image.capture_ref,
        from_x: 0,
        from_y: 0,
        to_window_ref: self.ref,
        to_x: 0,
        to_y: 0
      },
      'foreground'
    )
  );
  assert.deepEqual(f.effects, []);
});

test('both batch paths stop before the next input', async () => {
  const f = setup();
  const [other, self] = (await f.inventory()).windows;
  const steps = [
    command('status'),
    command('snapshot', { window_ref: self.ref }),
    command('type', { window_ref: other.ref, text: 'stop' })
  ];
  for (const [action, args] of [
    ['run_steps', { steps }],
    ['run_script', { script: JSON.stringify(steps) }]
  ]) {
    const result = await f.call(action, args);
    rejected(result);
    assert.equal(result.completed.length, 1);
  }
  assert.deepEqual(f.effects, []);
});

test('a change of identity during permission review invalidates control, connected state, elements and OCR', async () => {
  const f = setup();
  const [other] = (await f.inventory()).windows;
  const shot = await f.call('take_screenshot', { window_ref: other.ref });
  f.effects.length = 0;
  f.policy.data.grants = [];
  f.policy.ask = async () => {
    f.apps[0].ownedByHost = true;
    return 1;
  };
  rejected(await f.call('type', { window_ref: other.ref, text: 'stop' }));
  assert.equal((await f.call('status')).connected, null);
  assert.equal((await f.call('list')).connected, null);
  assert.equal(f.session.elements.size, 0);
  assert.equal(f.session.captures.size, 0);
  assert.equal(
    (await f.call('find', { capture_ref: shot.image.capture_ref })).code,
    'expired_capture'
  );
  assert.deepEqual(f.effects, []);
});

test('an occupied display survives removal and automatic release without moving any window', async () => {
  const f = setup();
  const lease = { ...f.screen, owner: key, close: async () => f.effects.push('close') };
  f.desktop.virtual.set(lease.id, lease);
  const inv = await f.inventory();
  for (const w of inv.windows) f.desktop.owners.set(w.key, key);
  rejected(
    await f.call('virtual_display', { operation: 'remove', display_ref: inv.screens[0].ref })
  );
  await release(f.desktop, key);
  assert.equal(f.desktop.virtual.get(lease.id), lease);
  assert.equal(lease.detached, true);
  assert.deepEqual(f.effects, []);
});

test('floating preview does not acquire a protected stream, display capture uses the native host only', async () => {
  const f = setup();
  const view = new FloatingPreview(f.platform, f.policy);
  const sender = Object.assign(new EventEmitter(), { send() {}, isDestroyed: () => false });
  const { windows, screens } = await f.inventory();
  for (const w of [...windows.slice(1), windows[0]]) {
    f.session.current = w.ref;
    f.session.target = w;
    view.watch(sender, f.session, true);
    assert.equal(f.effects.length, w === windows[0] ? 1 : 0);
  }
  view.unwatch(sender);
  const shot = await f.call('take_screenshot', { display_ref: screens[0].ref });
  assert.ok(shot.image.capture_ref);
  assert.deepEqual(f.effects, ['stream', 'capture']);
});
