import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { manage } from '../../desktop-electron/src/computer-use/management.js';
import { fail } from '../../desktop-electron/src/computer-use/platform.js';

async function fixture() {
  const info = { workspace: 'ws', conversation: 'one', readonly: false };
  const second = { ...info, conversation: 'two' };
  const app = {
    known: true,
    name: 'Synthetic',
    pid: 61,
    instance: 'a',
    path: '/a.app',
    bundle: 'a'
  };
  const bounds = { x: -460, y: 50, width: 300, height: 200 };
  const raw = {
    apps: [app],
    windows: [1, 2].map((id) => ({ pid: app.pid, id, title: String(id), bounds, onScreen: true })),
    screens: [{ id: 1, uuid: 'display', scale: 2, bounds }],
    cursor: { x: 25, y: 60 }
  };
  const policy = new Policy(null, async () => 1);
  policy.probe(info).enabled = policy.probe(second).enabled = true;
  const events = [];
  const view = {
    update() {},
    motion: new Map(),
    pointer() {
      events.push('preview-wait');
    },
    drag() {},
    hover(s, w, p, from, ms) {
      events.push({ from, ms, target: w.id });
    },
    armStop(stop) {
      assert.equal(view.escape, undefined);
      events.push('arm');
      view.escape = stop;
      return () => {
        events.push('release');
        view.old = stop;
        delete view.escape;
      };
    }
  };
  const platform = {
    async native(op) {
      assert.equal(op, 'inventory');
      return structuredClone(raw);
    },
    async movePointer(args, signal, begin) {
      assert.equal(view.escape, undefined);
      begin();
      events.push(args);
      platform.onInput?.(signal);
      return { arrived: true };
    },
    async cua(_, name, args, signal, begin) {
      assert.equal(view.escape, undefined);
      begin();
      events.push([name, args.window_id, args.delivery_mode]);
      platform.onInput?.(signal);
      return { data: { effect: 'confirmed' } };
    },
    async drag(args, signal, progress, verify) {
      verify();
      verify();
      events.push('down');
      try {
        platform.onInput(signal);
      } finally {
        events.push('up');
      }
      return { progress: 1 };
    }
  };
  const ctrl = new Controller(platform, policy, view);
  const s = ctrl.get(identity(info)),
    other = ctrl.get(identity(second));
  const [w, peer] = (await ctrl.inventory(s)).windows;
  const [otherW, otherPeer] = (await ctrl.inventory(other)).windows;
  ctrl.connect(s, w);
  ctrl.connect(other, otherW);
  s.elements.set('e', {
    version: w.version,
    token: 'element',
    frame: { x: -410, y: 70, w: 30, h: 40 }
  });
  s.captures.set('c', {
    window: w.key,
    version: w.version,
    width: 150,
    height: 80,
    x: 40,
    y: 10,
    fullWidth: 600,
    fullHeight: 400
  });
  const call = (action, args, delivery, who = info) =>
    ctrl.call({
      ...who,
      id: randomUUID(),
      request: { action, arguments: args, delivery }
    });
  return {
    ctrl,
    s,
    other,
    w,
    peer,
    otherW,
    otherPeer,
    policy,
    info,
    second,
    events,
    view,
    raw,
    platform,
    call
  };
}

test('background hover uses the element center, ignores legacy real and does not arm Esc', async () => {
  const f = await fixture();
  const r = await f.call('move_pointer', { element_ref: 'e', real: true });
  assert.equal(r.success, true);
  assert.equal(r.hover_ms, 500);
  assert.equal(r.real_pointer, false);
  assert.equal(r.verified, false);
  assert.equal(r.reobserve_required, true);
  assert.equal(f.events.length, 2);
  assert.deepEqual(f.events[0], { from: { x: -310, y: 150 }, ms: 0, target: 1 });
  assert.deepEqual([f.events[1].x, f.events[1].y, f.events[1].real], [-395, 90, false]);
});

test('foreground alone moves the physical cursor, crop and Retina mapping apply once without a visible preview', async () => {
  const f = await fixture();
  f.policy.update({ animation: true });
  const r = await f.call(
    'move_pointer',
    { capture_ref: 'c', x: 20, y: 30, hover_ms: 0 },
    'foreground'
  );
  assert.equal(r.real_pointer, true);
  assert.equal(r.motion_ms, 175);
  assert.equal(r.hover_ms, 0);
  const [arm, motion, args, release] = f.events;
  assert.deepEqual([arm, release, f.view.escape], ['arm', 'release', undefined]);
  assert.deepEqual(motion.from, f.raw.cursor);
  assert.deepEqual([args.x, args.y, args.real], [-430, 70, true]);
  f.view.old();
  assert.deepEqual(f.policy.data.held, {});
});

test('invalid dwell, untrusted animation, stale coordinates and read-only modes stop before any gesture', async () => {
  const f = await fixture();
  for (const hover_ms of [-1, 5001, 0.5, null, '1'])
    assert.equal(
      (await f.call('move_pointer', { element_ref: 'e', hover_ms })).code,
      'invalid_hover_ms'
    );
  for (const extra of [{ steps: 3 }, { duration_ms: 4 }, { button: 'left' }])
    assert.equal(
      (await f.call('move_pointer', { element_ref: 'e', ...extra })).code,
      'invalid_hover_option'
    );
  assert.equal(
    (
      await f.call('move_pointer', { element_ref: 'e' }, 'foreground', {
        ...f.info,
        readonly: true
      })
    ).code,
    'readonly_denied'
  );
  f.raw.windows[0].bounds.x++;
  assert.equal(
    (await f.call('move_pointer', { element_ref: 'e' }, 'foreground')).code,
    'stale_element'
  );
  assert.equal(f.events.length, 0);
});

for (const [action, args] of [
  ['move_pointer', { element_ref: 'e' }],
  ['press_key', { key: 'Tab' }],
  ['type', { text: 'fixture' }],
  ['click', { element_ref: 'e' }],
  ['scroll', { direction: 'down' }],
  ['drag', { capture_ref: 'c', from_x: 0, from_y: 0, to_x: 15, to_y: 20 }]
]) {
  test(`Escape during ${action} fences one window, cancels the sequence and preserves other work`, async () => {
    const f = await fixture();
    f.platform.onInput = (signal) => {
      assert.ok(f.view.escape);
      f.view.escape();
      assert.ok(signal.aborted);
      delete f.platform.onInput;
    };
    const r = await f.call(
      'run_steps',
      {
        steps: [
          { action, arguments: args },
          { action: 'type', arguments: { text: 'must not dispatch' } }
        ]
      },
      'foreground'
    );
    assert.equal(r.code, 'user_in_control');
    assert.equal(r.completed.length, 0);
    assert.equal(f.events.filter((e) => e === 'arm').length, 1);
    assert.equal(f.events.filter((e) => e === 'release').length, 1);
    if (action === 'drag') assert.equal(f.events.at(-1), 'up');
    assert.equal(f.policy.data.held[f.w.key], f.s.key);
    assert.equal(f.s.elements.size + f.s.captures.size, 0);
    assert.equal(
      (await f.call('type', { text: 'blocked' }, undefined, f.second)).code,
      'user_in_control'
    );
    assert.ok(
      (await f.call('type', { text: 'other', window_ref: f.otherPeer.ref }, undefined, f.second))
        .success
    );
    assert.ok((await f.call('type', { text: 'same session', window_ref: f.peer.ref })).success);
    assert.ok((await manage(f.ctrl, f.s, 'summary', {})).windows.some((item) => item.taken));
    await manage(f.ctrl, f.s, 'giveBack', { ref: f.w.ref });
    assert.ok((await f.call('type', { text: 'ok', window_ref: f.w.ref })).success);
    assert.equal(f.view.escape, undefined);
  });
}

test('no reservation during observation, explicit Escape, unavailable shortcut or failed background attempt', async () => {
  const f = await fixture();
  await f.call('list', {}, 'foreground');
  assert.ok((await f.call('press_key', { key: 'Escape' }, 'foreground')).success);
  assert.equal(f.events.length, 1);
  f.view.armStop = () => fail('desktop_stop_unavailable');
  const refused = await f.call('press_key', { key: 'Tab' }, 'foreground');
  assert.equal(refused.code, 'desktop_stop_unavailable');
  assert.equal(refused.dispatch, 'not_dispatched');
  f.platform.onInput = () => fail('driver_refused', 'fixture', { retryForeground: true });
  assert.equal((await f.call('press_key', { key: 'Tab' })).code, 'driver_refused');
  assert.deepEqual(f.events.at(-1), ['press_key', 1, 'background']);
  assert.equal(f.events.length, 2);
});

test('a fast hand-back never replays old writes and never cancels a different queued window', async () => {
  const f = await fixture();
  const entered = Promise.withResolvers();
  const finish = Promise.withResolvers();
  f.platform.movePointer = async (_args, _signal, begin) => {
    begin();
    entered.resolve();
    await finish.promise;
    return { arrived: true };
  };
  const first = f.call('move_pointer', { element_ref: 'e' }, 'foreground');
  await entered.promise;
  const stale = f.call('type', { text: 'stale', window_ref: f.otherW.ref }, undefined, f.second);
  const other = f.call(
    'type',
    { text: 'continue', window_ref: f.otherPeer.ref },
    undefined,
    f.second
  );
  f.view.escape();
  await manage(f.ctrl, f.s, 'giveBack', { ref: f.w.ref });
  finish.resolve();
  assert.equal((await first).code, 'user_in_control');
  assert.equal((await stale).code, 'user_in_control');
  assert.equal((await other).success, true);
  assert.deepEqual(f.events.filter(Array.isArray), [['type_text', 2, 'background']]);
  assert.ok((await f.call('type', { text: 'fresh' })).success);
});

test('Esc during a script preserves completed steps and holds even if the policy write fails', async () => {
  const f = await fixture();
  f.platform.script = async (_, signal, step) => {
    await step({ action: 'list', arguments: {} });
    await step({ action: 'press_key', arguments: { key: 'Tab' } });
    await step({ action: 'type', arguments: { text: 'must not dispatch' } });
  };
  const save = f.policy.save;
  f.platform.onInput = () => {
    f.policy.save = () => {
      throw new Error('simulated write failure');
    };
    f.view.escape();
    f.policy.save = save;
    delete f.platform.onInput;
  };
  const r = await f.call('run_script', { script: 'fixture' }, 'foreground');
  assert.equal(r.code, 'user_in_control');
  assert.match(r.error, /未能写入磁盘/);
  assert.deepEqual(
    r.completed.map((step) => step.action),
    ['list']
  );
  assert.deepEqual(f.events.filter(Array.isArray), [['press_key', 1, 'foreground']]);
  assert.equal(f.view.escape, undefined);
  assert.equal((await f.call('type', { text: 'blocked' })).code, 'user_in_control');
  await manage(f.ctrl, f.s, 'giveBack', { ref: f.w.ref });
  f.view.old();
  assert.ok((await f.call('type', { text: 'fresh' })).success);
});
