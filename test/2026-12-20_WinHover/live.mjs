// Windows only. All actionable windows belong to a newly compiled temporary fixture.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { FloatingPreview } from '../../desktop-electron/src/computer-use/floating-preview.js';

const temp = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'astrion-hover-')));
const exe = path.join(temp, 'Hover.exe');
const info = { workspace: 'hover-test', conversation: 'isolated', readonly: false };
const key = identity(info);
const platform = new Platform(
  path.resolve(process.argv[2] || 'desktop-electron/.cache/computer-use')
);
let child,
  seq = 0;
const policy = new Policy(null, async (a) =>
  a.kind === 'desktopAccess' || (a.pid === child.pid && !a.admin_target) ? 1 : 0
);
policy.data.sessions[key] = { enabled: true };
const view = new FloatingPreview(platform, policy);
view.update = () => {};
view.crop = (bytes, { x, y, width, height }) =>
  execFileSync(
    'python',
    [
      '-B',
      '-c',
      `import io,sys; from PIL import Image; sys.stdout.buffer.write(Image.open(io.BytesIO(sys.stdin.buffer.read())).crop((${x},${y},${x + width},${y + height})).tobytes())`
    ],
    { input: bytes, windowsHide: true }
  ).toString('base64');
const d = new Controller(platform, policy, view);
const inventory = d.inventory.bind(d);
d.inventory = async (...args) => {
  const inv = await inventory(...args);
  inv.apps = inv.apps.filter(
    (a) => a.pid === child.pid && !a.admin_target && a.path.toLowerCase() === exe.toLowerCase()
  );
  inv.windows = inv.windows.filter((w) => inv.apps.includes(w.app));
  return inv;
};
const s = d.get(key);
const call = async (action, args, delivery) => {
  const r = await d.call({
    ...info,
    id: String(++seq),
    request: { action, arguments: args, delivery }
  });
  assert.ok(r.success, `${action} ${r.code} ${r.driver_code || ''} ${r.error || ''}`);
  return r;
};
try {
  execFileSync('C:/Windows/Microsoft.NET/Framework64/v4.0.30319/csc.exe', [
    '/nologo',
    '/r:System.Windows.Forms.dll',
    '/r:System.Drawing.dll',
    '/out:' + exe,
    path.join(import.meta.dirname, 'Hover.cs')
  ]);
  child = spawn(exe, [], { windowsHide: false, stdio: ['pipe', 'pipe', 'inherit'] });
  const io = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const hwnd = Number((await io.next()).value);
  const state = async (op = 'state') => {
    child.stdin.write(op + '\n');
    return String((await io.next()).value)
      .split(' ')
      .map(Number);
  };
  const inv = await d.inventory(s);
  const root = inv.windows.find((w) => w.id === hwnd && w.pid === child.pid);
  assert.ok(
    root?.onScreen && root.screen.primary && root.bounds.width > 940 && root.bounds.height > 540
  );
  const window_ref = root.ref,
    display_ref = root.screen.ref;
  if (!root.foreground)
    await call('control_window', { window_ref, operation: 'activate' }, 'foreground');
  const assertActive = async () =>
    assert.ok((await d.inventory(s)).windows.some((w) => w.id === hwnd && w.foreground));
  await assertActive();
  const snap = await call('snapshot', { window_ref, include_screenshot: true });
  const button = snap.elements.find(
    (e) => e.element_ref && [e.title, e.name, e.label].includes('Hover only')
  );
  assert.ok(button?.frame, 'UIA button missing');
  const at = { window_ref, element_ref: button.element_ref };
  // On the active surface Windows can refresh the real cursor after the popup
  // opens. Check delivery and opening separately from the eventual visibility.
  const original = await state('reset');
  const attempted = await call('move_pointer', { ...at, hover_ms: 320 }, 'background');
  const transient = await state();
  assert.ok(transient[7] > 0 && transient[8] > 0 && transient[1] === 0);
  assert.deepEqual(transient.slice(5, 7), original.slice(5, 7));
  assert.equal(attempted.verified, false);
  console.log('active window, posted hover opened menu, still open:', Boolean(transient[4]));
  await state('cover');
  assert.ok((await d.inventory(s)).windows.some((w) => w.id !== hwnd && w.foreground));
  for (const animation of [false, true]) {
    policy.data.animation = animation;
    const start = await state('reset');
    const r = await call('move_pointer', { ...at, hover_ms: 320 }, 'background');
    const after = await state();
    assert.equal(r.real_pointer, false);
    assert.ok((await d.inventory(s)).windows.some((w) => w.id !== hwnd && w.foreground));
    assert.deepEqual(after.slice(5, 7), start.slice(5, 7));
    assert.deepEqual(after.slice(1, 5), [0, 640, 380, 1]);
    assert.ok(animation ? after[0] > 1 : after[0] === 1);
    console.log('background', animation, 'moves', after[0], 'menu open, stationary system pointer');
    if (!animation)
      await call(
        'move_pointer',
        { window_ref, capture_ref: snap.image.capture_ref, x: 180, y: 200, hover_ms: 20 },
        'background'
      );
  }
  await state('uncover');
  policy.data.animation = false;
  await assertActive();
  const target = { window_ref, capture_ref: snap.image.capture_ref };
  await call('move_pointer', { ...target, x: 200, y: 250, hover_ms: 30 }, 'foreground');
  await state('reset');
  const immediate = await call('move_pointer', { ...at }, 'foreground');
  const settled = await state();
  assert.equal(immediate.motion_ms, 0);
  assert.deepEqual(settled.slice(1, 7), [0, 640, 380, 1, 640, 380]);
  assert.ok(settled[7] >= 1);
  assert.equal(immediate.real_pointer, true);
  console.log('foreground instant, delayed menu visible, zero clicks');
  await call('move_pointer', { ...target, x: 200, y: 250, hover_ms: 30 }, 'foreground');
  await assertActive();
  const shot = await call('take_screenshot', { display_ref });
  const desktop = { display_ref, window_ref, capture_ref: shot.image.capture_ref, x: 640, y: 380 };
  policy.data.animation = true;
  await state('reset');
  const smooth = await call('move_pointer', desktop);
  const end = await state();
  assert.equal(smooth.motion_ms, 175);
  assert.deepEqual(end.slice(1, 7), [0, 640, 380, 1, 640, 380]);
  assert.ok(end[0] > 1);
  console.log('desktop smooth, moves', end[0], 'menu open, pointer retained, zero clicks');
  const read = await call('snapshot', { window_ref, include_screenshot: true });
  assert.ok(read.observations.some((e) => e.label === 'Hover menu open'));
  const cancelId = 'cancel-move';
  const pending = d.call({
    ...info,
    id: cancelId,
    request: {
      action: 'move_pointer',
      delivery: 'foreground',
      arguments: { window_ref, capture_ref: read.image.capture_ref, x: 900, y: 530, hover_ms: 3000 }
    }
  });
  const until = Date.now() + 5500;
  let moving;
  do {
    moving = await state();
  } while (moving[5] === 640 && Date.now() < until);
  d.cancel(cancelId);
  assert.equal((await pending).code, 'cancelled');
  const stopped = await state();
  assert.ok(stopped[5] > 640 && stopped[5] < 900 && stopped[1] === 0);
  console.log('UIA found the expanded menu, in-flight cancellation stopped movement', stopped[5]);
} finally {
  platform.close(key);
  if (child?.exitCode === null) {
    const done = once(child, 'exit');
    child.stdin.end('quit\n');
    await done;
  }
  fs.rmSync(temp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
}
