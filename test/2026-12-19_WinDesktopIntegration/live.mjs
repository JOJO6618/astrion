// Interactive only. Windows x64. No images leave this process or its local Pillow decoder.
import { spawn, execFileSync } from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { once } from 'node:events';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { manage } from '../../desktop-electron/src/computer-use/management.js';

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'astrion-screen-'));
const exe = path.join(tmp, 'ScreenFixture.exe');
const p = new Platform(path.resolve(process.argv[2] || 'desktop-electron/.cache/computer-use'));
const info = { workspace: 'screen-test', conversation: 'isolated', readonly: false };
const key = identity(info);
let child,
  seq = 0;
const consent = [];
const policy = new Policy(path.join(tmp, 'test.json'), async (app) => {
  if (app.kind === 'desktopAccess' || app.pid === child?.pid) {
    consent.push(app.kind || 'fixture');
    return 1;
  }
  return 0;
});
policy.data.sessions[key] = { enabled: true, pip: true };
function crop(bytes, { x, y, width, height }) {
  return execFileSync(
    'python',
    [
      '-B',
      '-c',
      `from PIL import Image;import sys,io; im=Image.open(io.BytesIO(sys.stdin.buffer.read()));sys.stdout.buffer.write(im.crop((${x},${y},${x + width},${y + height})).tobytes())`
    ],
    { input: bytes, windowsHide: true }
  ).toString('base64');
}
const d = new Controller(p, policy, { update() {}, pointer() {}, drag() {}, crop });
const s = d.get(key);
async function call(action, args, delivery, readonly = false) {
  return d.call({
    ...info,
    id: String(++seq),
    readonly,
    request: { action, arguments: args, delivery }
  });
}
async function ok(action, args) {
  const r = await call(action, args);
  assert.equal(r.success, true, `${action} ${r.code} ${r.error}`);
  return r;
}
let stop;
try {
  execFileSync('C:/Windows/Microsoft.NET/Framework64/v4.0.30319/csc.exe', [
    '/nologo',
    '/codepage:65001',
    '/r:System.Windows.Forms.dll',
    '/r:System.Drawing.dll',
    '/out:' + exe,
    path.resolve(import.meta.dirname, '../2026-12-19_WinCuaDesktop/DesktopFixture.cs')
  ]);
  await p.cua(key, 'get_cursor_position', {});
  const driver = p.drivers.get(key),
    rpc = driver.rpc.bind(driver);
  driver.rpc = async (...args) => {
    const row = await rpc(...args);
    if (row?.isError)
      console.log(
        'driver code',
        row.structuredContent?.code,
        row.content?.[0]?.text?.match(
          /.{0,32}(?:astrion_guard|desktop_[a-z_]+|pointer_changed|unknown argument|invalid argument).{0,48}/gi
        )
      );
    return row;
  };
  const initial = await d.inventory(s);
  assert.equal(initial.ready, true);
  child = spawn(exe, [], { windowsHide: false, stdio: ['pipe', 'pipe', 'ignore'] });
  const io = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const [main, cover] = String((await io.next()).value)
    .split(' ')
    .map(Number);
  const command = async (op) => {
    child.stdin.write(op + '\n');
    return (await io.next()).value;
  };
  const state = async () =>
    String(await command('state'))
      .split(' ')
      .map(Number);
  const inv = await d.inventory(s);
  const root = inv.windows.find((w) => w.id === main && w.pid === child.pid);
  const screen = inv.screens.find((t) => t.primary);
  assert.ok(
    root?.foreground &&
      root.onScreen &&
      root.bounds.width === screen.pixel_width &&
      root.bounds.height === screen.pixel_height
  );
  const display_ref = screen.ref;
  async function capture() {
    const now = await d.inventory(s);
    assert.ok(
      now.windows.find((t) => t.foreground && t.pid === child.pid && [main, cover].includes(t.id))
    );
    const shot = await ok('take_screenshot', { display_ref });
    assert.equal(shot.image.width, screen.pixel_width);
    const rect = s.desktopFrame.scene.masks;
    console.log(
      'capture',
      shot.image.width,
      shot.image.height,
      'mask count',
      rect.length,
      'target masked',
      rect.some(([l, t, r, b]) => l <= 600 && r > 600 && t <= 400 && b > 400)
    );
    return { display_ref, window_ref: root.ref, capture_ref: shot.image.capture_ref };
  }
  const first = await capture();
  const protectedClient = new Platform(p.dir, () => [child.pid]);
  const hidden = await protectedClient.native('capture', s.previewDesktop.desktop.params);
  assert.equal(
    hidden.scene.visible.some((w) => w.id === main),
    false
  );
  assert.ok(hidden.scene.masks.some(([l, t, r, b]) => l <= 600 && r > 600 && t <= 400 && b > 400));
  const hiddenColor = crop(Buffer.from(hidden.png, 'base64'), {
    x: 600,
    y: 400,
    width: 1,
    height: 1
  });
  assert.deepEqual([...Buffer.from(hiddenColor, 'base64')], [104, 104, 104, 255]);
  await assert.rejects(
    protectedClient.native('desktop_probe', {
      ...s.previewDesktop.desktop.params,
      points: [{ x: 600, y: 400 }]
    }),
    { code: 'protected_point' }
  );
  console.log('protected PID not visible, pixel masked, hit rejected');
  const target = { ...first, x: 600, y: 400 };
  assert.equal((await call('click', target, undefined, true)).code, 'readonly_denied');
  assert.equal((await call('click', target, 'background')).code, 'background_unavailable');
  const summary = await manage(d, s, 'summary', {});
  assert.equal(summary.desktop, true);
  await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(Error('no preview')), 6000);
    stop = p.stream(s.previewDesktop.desktop.params, (frame, error) => {
      if (frame || error) {
        clearTimeout(timer);
        stop();
        if (error) reject(Error(String(error)));
        else resolve();
      }
    });
  });
  console.log('preview ok');
  await ok('click', target);
  assert.equal((await state())[0], 1);
  assert.equal((await call('click', target)).code, 'expired_capture');
  await ok('scroll', { ...(await capture()), x: 700, y: 460, direction: 'up', amount: 1 });
  assert.equal((await state())[2], 120);
  await ok('drag', {
    ...(await capture()),
    from_x: 700,
    from_y: 460,
    to_x: 820,
    to_y: 460,
    duration_ms: 200
  });
  assert.equal((await state())[6], 120);
  await command('focus');
  await ok('press_key', { ...(await capture()), key: '7' });
  assert.equal((await state())[10], 1);
  const dragCap = await capture();
  const oldCount = (await state())[8];
  const pending = call('drag', {
    ...dragCap,
    from_x: 700,
    from_y: 460,
    to_x: 1000,
    to_y: 460,
    duration_ms: 1500
  });
  const deadline = Date.now() + 6500;
  while ((await state())[8] === oldCount && Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
  await manage(d, s, 'takeover', { ref: display_ref });
  const interrupted = await pending;
  assert.equal(interrupted.code, 'cancelled');
  const afterCancel = await state();
  assert.equal(afterCancel[8], oldCount + 1);
  assert.ok(afterCancel[6] < 300);
  assert.equal(
    execFileSync(
      'python',
      ['-B', '-c', `import win32api;print(bool(win32api.GetAsyncKeyState(1)&32768))`],
      { windowsHide: true, encoding: 'utf8' }
    ).trim(),
    'False'
  );
  await manage(d, s, 'giveBack', { ref: display_ref });
  console.log('takeover interrupted drag and button is up');
  const stale = await capture();
  await command('cover');
  const blocked = await call('click', { ...stale, x: 600, y: 400 });
  assert.equal(blocked.success, false);
  assert.equal(blocked.dispatch, 'not_dispatched');
  assert.equal((await state())[1], 0);
  console.log('blocked:', blocked.code, 'consent', consent);
  await manage(d, s, 'takeover', { ref: display_ref });
  assert.equal((await call('click', target)).code, 'user_in_control');
  await manage(d, s, 'giveBack', { ref: display_ref });
  await manage(d, s, 'stopDesktop', {});
  assert.ok(!s.previewDesktop && !s.capture && !s.share);
  console.log('desktop integration passed');
} finally {
  stop?.();
  p.close(key);
  if (child?.exitCode === null) {
    const done = once(child, 'exit');
    child.stdin.end('quit\n');
    await done;
  }
  fs.rmSync(tmp, { recursive: true, force: true });
}
