import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { manage } from '../../desktop-electron/src/computer-use/management.js';
import { windowsDriverFailure } from '../../desktop-electron/src/computer-use/platform.js';
import { buildCatalog } from '../../desktop-electron/src/computer-use/windows-apps.js';
import { rememberLaunch } from '../../desktop-electron/src/computer-use/windows-launch.js';

const bounds = { x: 0, y: 0, width: 2560, height: 1440 };
const info = { workspace: 'lab', conversation: 'one', readonly: false };
const key = identity(info);
const entry = { path: 'C:\\Games\\launcher.exe', bundle: 'launcher.exe', name: 'Game' };
function fixture() {
  const asks = [],
    sent = [];
  const policy = new Policy(null, async (app) => {
    asks.push(app.kind ?? app.name);
    return 1;
  });
  policy.data.sessions[key] = { enabled: true };
  policy.save = () => {};
  const inv = {
    screens: [{ id: 1, uuid: 's1', bounds, work: bounds, scale: 1 }],
    apps: [],
    windows: [],
    desktop_ready: true
  };
  function add(pid, name, title = name) {
    const app = {
      pid,
      name,
      instance: `${pid}:0001:${name}`,
      path: `C:\\Games\\${name}.exe`,
      bundle: `${name.toLowerCase()}.exe`,
      known: true,
      started_ms: Date.now()
    };
    inv.apps.push(app);
    inv.windows.push({ id: pid + 1, pid, title, onScreen: true, bounds });
    return app;
  }
  const png = Buffer.alloc(24);
  png.writeUInt32BE(0x89504e47);
  png.writeUInt32BE(bounds.width, 16);
  png.writeUInt32BE(bounds.height, 20);
  const scene = (a) => ({
    visible: a.allowed.map(({ id }) => ({ id, rect: [0, 0, 2560, 1440] })),
    masks: [],
    foreground: 101,
    focus: 12
  });
  const platform = {
    windows: true,
    root: 101,
    hit: 103,
    async native(op, a) {
      if (op === 'inventory') return structuredClone(inv);
      if (op === 'presence') return { related: [], running: [false] };
      if (op === 'inspect') return { minimized: false };
      if (op === 'capture') return { png: png.toString('base64'), scene: scene(a) };
      if (op === 'desktop_probe')
        return {
          scene: scene(a),
          points: a.points.map((p) => ({ ...p, root: this.root, hit: this.hit }))
        };
      throw Error(op);
    },
    async cua(_key, name, args, _signal, before) {
      await before();
      sent.push({ name, args });
      return { data: this.receipt ?? {} };
    }
  };
  const d = new Controller(platform, policy, {
    update() {},
    pointer() {},
    crop() {
      return 'pixel';
    }
  });
  const s = d.get(key);
  const call = (action, args, delivery) =>
    d.call({ ...info, id: 'test', request: { action, arguments: args, delivery } });
  async function capture(refresh = false) {
    const display_ref = (await call('list_displays', {})).displays[0].display_ref;
    const r = await call('take_screenshot', { display_ref, refresh });
    assert.equal(r.success, true, r.error);
    return {
      display_ref,
      window_ref: r.windows.find((w) => w.app === 'Explorer')?.window_ref,
      capture_ref: r.image.capture_ref,
      count: 2,
      x: 37,
      y: 815
    };
  }
  return { d, s, platform, policy, call, capture, add, inv, asks, sent };
}

function overlays() {
  const f = fixture();
  f.add(200, 'OverlayA');
  f.add(300, 'OverlayB');
  f.add(100, 'Explorer', 'Program Manager');
  return f;
}

test('desktop, single window, desktop reuses both grants but rejects old pixels', async () => {
  const f = overlays();
  const point = await f.capture();
  assert.equal((await f.call('click', point)).dispatch, 'dispatched_unverified');
  assert.equal(f.sent[0].args.astrion_guard.root, 101);
  assert.equal(f.sent[0].args.count, 2);
  const old = await f.capture();
  assert.equal((await f.call('connect', { window_ref: old.window_ref })).success, true);
  assert.equal(f.s.previewDesktop, null);
  assert.equal((await manage(f.d, f.s, 'summary', {})).desktopGranted, true);
  assert.equal((await f.call('click', old)).code, 'expired_capture');
  const next = await f.capture(true);
  assert.equal((await f.call('click', { ...next, x: 48, y: 824 })).verified, false);
  assert.deepEqual(f.asks, ['desktopAccess', 'Explorer']);
  assert.equal(f.sent.length, 2);
  await f.call('connect', { window_ref: next.window_ref });
  await manage(f.d, f.s, 'stopDesktop', {});
  await f.capture();
  assert.equal(f.asks.at(-1), 'desktopAccess');
  assert.equal(f.asks.filter((a) => a === 'desktopAccess').length, 2);
});

test('new instances remain masked until scope expands, new screen needs consent', async () => {
  const f = overlays();
  await f.capture();
  f.add(400, 'Other');
  await f.capture();
  assert.equal(f.s.desktopFrame.visible.length, 3);
  await f.capture(true);
  assert.equal(f.s.desktopFrame.visible.length, 4);
  f.inv.screens[0].uuid = 'other';
  await f.capture();
  assert.deepEqual(f.asks, ['desktopAccess', 'desktopAccess', 'desktopAccess']);
});

test('a real cover is refused before any input permit or Cua call', async () => {
  const f = overlays();
  f.platform.root = 201;
  const r = await f.call('click', await f.capture());
  assert.equal(r.code, 'desktop_target_changed');
  assert.equal(r.dispatch, 'not_dispatched');
  assert.deepEqual(f.asks, ['desktopAccess']);
  assert.equal(f.sent.length, 0);
});

test('a replaced child HWND during permission prompts invalidates the double-click', async () => {
  const f = overlays();
  const point = await f.capture();
  f.policy.ask = async () => {
    f.platform.hit++;
    return 1;
  };
  const r = await f.call('click', point);
  assert.equal(r.code, 'desktop_hit_changed');
  assert.equal(r.dispatch, 'not_dispatched');
  assert.equal(f.sent.length, 0);
});

test('same title, exe, app name and catalog aliases work with list and wait_for', async () => {
  const f = fixture();
  const app = f.add(100, 'HYP', '米哈游启动器');
  f.s.catalog = {
    rows: [{ path: app.path, aliases: new Set(['游戏别名']) }],
    until: Date.now() + 10000
  };
  for (const search of ['米哈游', 'hyp.exe', 'HYP', '游戏别名']) {
    const result = await f.call('list', { app: search });
    const wait = await f.call('wait_for', { app: search, timeout_ms: 0 });
    assert.equal(wait.condition, 'satisfied', wait.error);
    assert.equal(wait.matches[0].window_ref, result.apps[0].windows[0].window_ref);
  }
});

test('secure desktop pauses exactly one launch, Cua descendant receipt is a candidate only', async (t) => {
  const f = fixture();
  const real = fs.realpathSync.native,
    stat = fs.statSync;
  t.mock.method(fs.realpathSync, 'native', (p, ...args) =>
    p === entry.path ? p : real(p, ...args)
  );
  t.mock.method(fs, 'statSync', (p, ...args) =>
    stat(p === entry.path ? new URL(import.meta.url) : p, ...args)
  );
  const rows = buildCatalog([{ name: 'Game', launch_path: entry.path }], {}, f.inv);
  f.s.catalog = { rows, until: Date.now() + 10000 };
  f.platform.receipt = { pid: 100, windows: [{ window_id: 101 }] };
  let polls = 0;
  const native = f.platform.native.bind(f.platform);
  f.platform.native = async (op, args) => {
    if (op === 'inventory' && f.sent.length) {
      if (++polls === 1) return { ...f.inv, desktop_ready: false };
      if (polls === 2) throw Object.assign(Error(), { code: 'screens_unavailable' });
      if (polls === 3) {
        f.add(101, 'launcher', 'Splash');
        f.add(100, 'HYP', '米哈游启动器').path = 'D:\\Elsewhere\\HYP.exe';
      }
    }
    return native(op, args);
  };
  const r = await f.call('launch_app', { launch_ref: rows[0].launch_ref });
  assert.equal(r.reason, 'possible_handoff', r.error);
  assert.equal(r.verified, false);
  assert.equal(r.candidates[0].app, 'HYP');
  assert.equal(r.candidates[0].owned, false);
  assert.equal(
    f.policy.allowed(
      key,
      f.inv.apps.find((app) => app.name === 'HYP')
    ),
    false
  );
  const again = await f.call('list', { app: 'launcher.exe' });
  assert.equal(again.pending_launch.candidates[0].window_ref, r.candidates[0].window_ref);
  assert.equal(f.sent.length, 1);
});

test('late handoff excludes old and protected instances, expires without relaunching', async () => {
  const f = fixture();
  f.add(400, 'Old');
  rememberLaunch(f.s, entry, { pid: 77 }, f.inv, Date.now());
  f.add(500, 'Host').ownedByHost = true;
  f.add(100, 'HYP');
  const r = await f.call('wait_for', { app: 'launcher.exe', timeout_ms: 0 });
  assert.equal(r.condition, 'not_satisfied');
  assert.deepEqual(
    r.pending_launch.candidates.map((w) => w.app),
    ['HYP']
  );
  f.s.pendingLaunch.expires = 0;
  assert.equal((await f.call('list', {})).pending_launch, undefined);
  assert.equal(f.sent.length, 0);
});

test('higher integrity blocks both routes and desktop input before dispatch', async () => {
  const f = fixture();
  f.add(100, 'Explorer').higher_integrity = true;
  const w = (await f.call('list', {})).apps[0].windows[0];
  assert.equal(w.input_blocked, 'elevation_required');
  for (const delivery of ['background', 'foreground']) {
    const r = await f.call('click', { window_ref: w.window_ref, x: 5, y: 8 }, delivery);
    assert.equal(r.code, 'elevation_required');
    assert.equal(r.dispatch, 'not_dispatched');
  }
  assert.equal((await f.call('click', await f.capture())).code, 'elevation_required');
  assert.equal(f.sent.length, 0);
  assert.deepEqual(f.asks, ['desktopAccess']);
});

test('Cua UIPI diagnostics are redacted, never retried, uncertain dispatch stays uncertain', () => {
  for (const [data, text] of [
    [{ code: 'background_uipi_blocked', effect: 'refused' }, ''],
    [{}, 'UIPI: target hwnd 0x1234 (pid 678) is at High integrity']
  ]) {
    assert.throws(
      () => windowsDriverFailure(true, data, text),
      (e) => {
        assert.equal(e.code, 'elevation_required');
        assert.equal(e.extra.retryForeground, false);
        assert.equal(e.extra.dispatch, data.effect ? 'not_dispatched' : undefined);
        assert.doesNotMatch(e.message + JSON.stringify(e.extra), /0x1234|678/);
        return true;
      }
    );
  }
});
