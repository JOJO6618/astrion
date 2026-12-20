import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { manage } from '../../desktop-electron/src/computer-use/management.js';
import {
  buildCatalog,
  installedWindows,
  resolveWindows
} from '../../desktop-electron/src/computer-use/windows-apps.js';

const info = { workspace: 'lab', conversation: 'one', readonly: false };
function fixture() {
  const shared = { x: -600, y: 0, width: 600, height: 400 };
  const app = {
    pid: 42,
    instance: '42:00112233:App',
    path: 'C:/Test.exe',
    bundle: 'test.exe',
    name: 'Test',
    known: true
  };
  const screen = { id: 123, uuid: 'screen', bounds: shared, work: shared, scale: 1.5 };
  const inv = {
    apps: [app],
    windows: [{ id: 48, pid: 42, onScreen: true, bounds: shared }],
    screens: [screen],
    desktop_ready: true
  };
  const scene = {
    visible: [{ id: 48, rect: [0, 0, 600, 400] }],
    masks: [],
    foreground: 48,
    focus: 7
  };
  const png = Buffer.alloc(24);
  png.writeUInt32BE(0x89504e47);
  png.writeUInt32BE(600, 16);
  png.writeUInt32BE(400, 20);
  const controls = { consent: true, sent: [], asked: [], scene, inv, hit: 48 };
  const policy = new Policy(null, async (app) => {
    controls.asked.push(app.kind ?? 'app');
    return controls.consent ? 1 : 0;
  });
  const key = identity(info);
  policy.data.sessions[key] = { enabled: true, pip: true };
  policy.save = () => {};
  const platform = {
    windows: true,
    async native(op, a) {
      if (op === 'inventory') return inv;
      if (op === 'capture') return { png: png.toString('base64'), scene: structuredClone(scene) };
      if (op === 'desktop_probe')
        return { scene, points: a.points.map((p) => ({ ...p, root: controls.hit })) };
      throw Error(op);
    },
    async cua(key, name, args, signal, before) {
      await before();
      controls.sent.push({ name, args });
      return { data: {} };
    }
  };
  const d = new Controller(platform, policy, {
    update() {},
    pointer() {},
    drag() {},
    crop() {
      return 'ok';
    }
  });
  const s = d.get(key);
  const call = (action, args, delivery, readonly = false) =>
    d.call({ ...info, id: 'request', readonly, request: { action, arguments: args, delivery } });
  const snapshot = async () => {
    const { displays } = await call('list_displays', {});
    const display_ref = displays[0].display_ref;
    const result = await call('take_screenshot', { display_ref });
    if (!result.success) return result;
    return {
      display_ref,
      window_ref: result.windows[0]?.window_ref,
      capture_ref: result.image.capture_ref,
      x: 20,
      y: 40
    };
  };
  return Object.assign(controls, { d, s, policy, call, snapshot });
}

test('desktop consent, physical negative origin, separate control grants and one-use image', async () => {
  const f = fixture();
  const point = await f.snapshot();
  assert.equal((await f.call('click', point, 'background')).code, 'background_unavailable');
  assert.equal((await f.call('click', point, undefined, true)).code, 'readonly_denied');
  const result = await f.call('click', point);
  assert.equal(result.dispatch, 'dispatched_unverified');
  assert.equal(result.delivery, 'foreground');
  assert.equal(f.sent[0].args.x, -580);
  assert.equal(f.sent[0].args.astrion_guard.root, 48);
  assert.deepEqual(f.asked, ['desktopAccess', 'app']);
  assert.equal((await f.call('click', point)).code, 'expired_capture');
});
for (const [name, modify, code] of [
  [
    'moved target',
    (f) => {
      f.hit = 50;
    },
    'desktop_hit_changed'
  ],
  [
    'new overlay',
    (f) => f.scene.visible.unshift({ id: 90, rect: [0, 0, 50, 50] }),
    'desktop_hit_changed'
  ],
  [
    'new topology',
    (f) => {
      f.inv.screens[0].scale = 2;
    },
    'expired_capture'
  ],
  [
    'locked',
    (f) => {
      f.inv.desktop_ready = false;
    },
    'user_in_control'
  ],
  [
    'limited scope',
    (f) => {
      f.policy.data.scope = 'limited';
    },
    'window_out_of_scope'
  ],
  [
    'permission refused',
    (f) => {
      f.consent = false;
    },
    'application_denied'
  ],
  [
    'expired',
    (f) => {
      f.s.desktopFrame.expires = 0;
    },
    'expired_capture'
  ]
])
  test(`reject ${name} before dispatch`, async () => {
    const f = fixture(),
      args = await f.snapshot();
    modify(f);
    assert.equal((await f.call('click', args)).code, code);
    assert.equal(f.sent.length, 0);
  });
test('protected pixels block input and focus changes block keys', async () => {
  const f = fixture();
  f.scene.masks.push([10, 10, 60, 60]);
  assert.equal((await f.call('click', await f.snapshot())).code, 'protected_point');
  const point = await f.snapshot();
  f.scene.focus++;
  assert.equal((await f.call('press_key', { ...point, key: '7' })).code, 'desktop_focus_changed');
  assert.equal(f.sent.length, 0);
});
test('takeover and stop clear input and captured pixels', async () => {
  const f = fixture(),
    point = await f.snapshot();
  await manage(f.d, f.s, 'takeover', { ref: point.display_ref });
  assert.equal((await f.call('click', point)).code, 'user_in_control');
  await manage(f.d, f.s, 'stopDesktop', {});
  assert.equal(f.s.share, null);
  assert.equal(f.s.capture, null);
  assert.equal(f.s.previewDesktop, null);
});
test('packaged search and cursors preserve the entry identity without exposing executable paths', async () => {
  const items = ['Editor', 'Viewer'].map((id) => ({
    name: '记事本',
    id: 'Example_123!' + id,
    exe: 'Notepad.exe'
  }));
  const rows = buildCatalog([], { start: items, manifest: items }, { apps: [] });
  const s = { catalog: { rows, until: Date.now() + 5000, errors: [], cursors: new Map() } };
  const page = async (a) =>
    installedWindows({}, s, { apps: [], windows: [] }, { app: 'notepad.exe', limit: 1, ...a });
  const first = await page({});
  const second = await page({ cursor: first.next_cursor });
  assert.equal(first.total, 2);
  assert.equal(second.next_cursor, null);
  assert.notEqual(first.installed[0].launch_ref, second.installed[0].launch_ref);
  assert.doesNotMatch(JSON.stringify(first), /AppsFolder/);
  await assert.rejects(resolveWindows({}, { s }, 'notepad.exe'), { code: 'ambiguous_application' });
  await assert.rejects(page({ app: 'different', cursor: first.next_cursor }), {
    code: 'expired_cursor'
  });
  assert.equal(
    (await resolveWindows({}, { s }, '记事本', first.installed[0].launch_ref)).aumid,
    items[0].id
  );
});
