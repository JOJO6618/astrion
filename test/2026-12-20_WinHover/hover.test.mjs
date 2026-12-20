import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { FloatingPreview } from '../../desktop-electron/src/computer-use/floating-preview.js';
import { fail } from '../../desktop-electron/src/computer-use/platform.js';

async function fixture(admin = false) {
  const info = { workspace: 'lab', conversation: 'hover', readonly: false };
  const key = identity(info);
  const policy = new Policy(null, async () => 1);
  policy.data.sessions[key] = { enabled: true };
  const app = {
    pid: 31,
    instance: '31:1200:demo',
    bundle: 'demo.exe',
    path: process.execPath,
    known: true,
    admin_target: admin
  };
  const bounds = { x: -800, y: 20, width: 800, height: 600 };
  const inv = {
    cursor: { x: -780, y: 100 },
    desktop_ready: true,
    apps: [app],
    screens: [{ id: 1, uuid: 'DISPLAY1', bounds, scale: 1 }],
    windows: [{ id: 42, pid: 31, onScreen: true, foreground: true, bounds }]
  };
  const scene = { visible: [{ id: 42, rect: [0, 0, 800, 600] }], masks: [], foreground: 42 };
  const bytes = Buffer.alloc(24);
  bytes.writeUInt32BE(0x89504e47);
  bytes.writeUInt32BE(800, 16);
  bytes.writeUInt32BE(600, 20);
  const png = bytes.toString('base64');
  const calls = [],
    packets = [];
  const platform = {
    windows: true,
    adminDriver: admin ? {} : null,
    adminSession: () => 'test-session',
    ensureAdmin: async () => false,
    async native(op, args) {
      if (op === 'inventory') return structuredClone(inv);
      if (op === 'check_target')
        return { bounds, hit: true, hit_id: 43, foreground: true, unlocked: true };
      if (op === 'capture') return { png, scene };
      if (op === 'desktop_probe')
        return {
          scene,
          points: args.points.map((p) => ({ ...p, root: 42, pid: 31, hit: 43, ticks: '1200' }))
        };
      throw Error(op);
    },
    async adminCua(k, target, ...args) {
      assert.ok(admin);
      assert.equal(target.instance, app.instance);
      return send(...args);
    },
    async cua(k, ...args) {
      assert.ok(!admin);
      return send(...args);
    }
  };
  async function send(name, args, signal, before) {
    await before();
    if (name === 'get_window_state')
      return {
        data: {
          pid: 31,
          window_id: 42,
          elements: [
            { role: 'Button', element_token: 't', frame: { x: -600, y: 140, w: 80, h: 40 } }
          ]
        },
        png
      };
    assert.equal(name, 'move_cursor');
    calls.push(args);
    if (platform.refuse && args.delivery_mode === 'background')
      fail('driver_refused', 'refused', { refused: true, retryForeground: true });
    return { data: {} };
  }
  const view = new FloatingPreview(platform, policy);
  view.update = () => {};
  view.crop = () => 'ok';
  view.pointer = () => assert.fail('hover cannot wait for preview');
  view.push = (_, packet) => packets.push(packet);
  const d = new Controller(platform, policy, view),
    s = d.get(key);
  const call = (action, args, delivery, readonly = false) =>
    d.call({ ...info, readonly, id: 'one', request: { action, arguments: args, delivery } });
  const { window_ref } = (await call('list', {})).apps[0].windows[0];
  const { display_ref } = (await call('list_displays', {})).displays[0];
  if (admin) await policy.permit(key, app, new AbortController().signal);
  const snap = await call('snapshot', { window_ref, include_screenshot: true });
  const point = { window_ref, capture_ref: snap.image.capture_ref, x: 15, y: 25 };
  const element = { window_ref, element_ref: snap.elements[0].element_ref };
  const desktop = async () => ({
    window_ref,
    display_ref,
    capture_ref: (await call('snapshot', { display_ref })).image.capture_ref,
    x: 15,
    y: 25
  });
  return { calls, packets, policy, platform, view, s, call, point, element, desktop, scene };
}

test('element center uses screen coordinates and the preview never adds a second wait', async () => {
  const f = await fixture();
  f.policy.data.animation = true;
  f.view.watchers.set(1, { s: f.s, ref: f.element.window_ref, visible: true });
  const r = await f.call('move_pointer', f.element);
  assert.equal(r.dispatch, 'dispatched_unverified');
  assert.equal(r.reobserve_required, true);
  assert.equal(r.real_pointer, false);
  assert.equal(r.hover_ms, 500);
  const [args] = f.calls;
  assert.deepEqual([args.x, args.y], [-560, 160]);
  assert.ok(!args.element_token);
  assert.equal(args.astrion_guard.motion_ms, 175);
  assert.equal(f.view.waits.size, 0);
  assert.deepEqual(
    f.packets.map((p) => [p.type, p.ms]),
    [['motion', 175]]
  );
});
test('animated real move works with no preview and dwell is independent', async () => {
  const f = await fixture();
  for (const on of [false, true]) {
    f.policy.data.animation = on;
    const r = await f.call('move_pointer', { ...f.point, hover_ms: 0 }, 'foreground');
    assert.equal(r.real_pointer, true);
    assert.equal(r.motion_ms, on ? 175 : 0);
    assert.equal(r.hover_ms, 0);
    assert.deepEqual(f.calls.at(-1).astrion_guard.points[0], {
      root: 42,
      pid: 31,
      ticks: '1200',
      x: -785,
      y: 45,
      hit: 43
    });
  }
});
test('explicit background cannot escalate and implicit retry requires a refusal', async () => {
  const f = await fixture();
  f.platform.refuse = true;
  assert.equal((await f.call('move_pointer', f.point, 'background')).code, 'driver_refused');
  assert.equal((await f.call('move_pointer', f.point)).real_pointer, true);
  assert.deepEqual(
    f.calls.map((a) => a.delivery_mode),
    ['background', 'background', 'foreground']
  );
});
test('no animation overrides, stale references, invalid dwell or read-only input', async () => {
  const f = await fixture();
  for (const hover_ms of [-1, 0.2, '100', null, 5001])
    assert.equal((await f.call('move_pointer', { ...f.point, hover_ms })).code, 'invalid_hover_ms');
  for (const a of [
    { motion_ms: 200 },
    { animation: true },
    { button: 'left' },
    { duration_ms: 100 },
    { capture_ref: 'stale' }
  ])
    assert.equal((await f.call('move_pointer', { ...f.point, ...a })).success, false);
  await assert.rejects(f.call('move_pointer', { ...f.point, astrion_guard: {} }), {
    code: 'reserved_argument'
  });
  assert.equal((await f.call('move_pointer', f.point, undefined, true)).code, 'readonly_denied');
  assert.equal(f.calls.length, 0);
});
test('desktop hover requires a fresh unmasked frame and validated hit', async () => {
  const f = await fixture();
  const args = await f.desktop();
  assert.equal((await f.call('move_pointer', args, 'background')).code, 'background_unavailable');
  assert.equal((await f.call('move_pointer', args)).real_pointer, true);
  assert.equal(f.calls[0].scope, 'desktop');
  assert.equal(f.calls[0].x, -785);
  assert.equal((await f.call('move_pointer', args)).code, 'expired_capture');
  f.scene.masks = [[0, 0, 30, 30]];
  assert.equal((await f.call('move_pointer', await f.desktop())).code, 'protected_point');
  assert.equal(f.calls.length, 1);
});
test('administrator hover uses only its approved driver for window and desktop', async () => {
  const f = await fixture(true);
  assert.ok((await f.call('move_pointer', f.element)).success);
  assert.ok((await f.call('move_pointer', await f.desktop())).success);
  assert.equal(f.calls.length, 2);
});
test('a batch honors delivery and the same motion preference', async () => {
  const f = await fixture();
  f.policy.data.animation = true;
  const r = await f.call(
    'run_steps',
    { steps: [{ action: 'move_pointer', arguments: f.point }] },
    'foreground'
  );
  assert.equal(r.success, true);
  assert.equal(f.calls[0].delivery_mode, 'foreground');
  assert.equal(f.calls[0].astrion_guard.motion_ms, 175);
});
