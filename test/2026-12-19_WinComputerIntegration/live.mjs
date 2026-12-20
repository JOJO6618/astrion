// Run explicitly on an unlocked, idle Windows desktop. Operate only our child processes.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import fs from 'node:fs';
import path from 'node:path';
import { tmpdir } from 'node:os';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { nativeTarget } from '../../desktop-electron/src/computer-use/windows.js';
import { manage } from '../../desktop-electron/src/computer-use/management.js';

const dir = path.resolve(process.argv[3] || 'desktop-electron/.cache/computer-use');
const temp = fs.mkdtempSync(path.join(tmpdir(), 'astrion-cu-'));
const platform = new Platform(dir);
const info = { workspace: 'test', conversation: 'windows', readonly: false };
const key = identity(info);
let child,
  seq = 0;
const policy = new Policy(path.join(temp, 'settings.json'), async (app) =>
  app.pid === child?.pid ? 1 : 0
);
const d = new Controller(platform, policy, { update() {}, pointer() {}, drag() {} });
const s = d.get(key);
const call = (action, args = {}, delivery, readonly = false) =>
  d.call({
    ...info,
    id: String(++seq),
    readonly,
    request: { action, arguments: args, ...(delivery ? { delivery } : {}) }
  });
async function ok(action, ...args) {
  const r = await call(action, ...args);
  assert.equal(r.success, true, `${action}: ${r.code} ${r.error}`);
  return r;
}
async function connect(id) {
  const inv = await d.inventory(s);
  const w = inv.windows.find((t) => t.pid === child.pid && t.id === id);
  assert.ok(w, `test window ${id} missing, child windows: ${inv.windows.filter(t => t.pid === child.pid).map(t => t.id)}`);
  const hidden = await new Platform(dir, () => [child.pid]).native('inventory');
  assert.ok(!hidden.windows.some((t) => t.pid === child.pid));
  assert.ok(!hidden.apps.some((t) => t.pid === child.pid));
  const list = await ok('list', { title: w.title });
  assert.ok(list.apps.some((a) => a.windows.some((v) => v.window_ref === w.ref)));
  await ok('connect', { window_ref: w.ref });
  assert.equal((await call('press_key', { key: 'a' }, undefined, true)).code, 'readonly_denied');
  assert.equal(policy.data.grants.length, 0);
  return w;
}
async function shutdown() {
  if (!child || child.exitCode !== null) return;
  const exit = once(child, 'exit');
  child.kill();
  await exit;
}
async function native() {
  child = spawn(path.resolve(process.argv[2]), [], {
    windowsHide: false,
    stdio: ['pipe', 'pipe', 'inherit']
  });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const [id, cover] = (await lines.next()).value.split(' ').map(Number);
  async function cmd(op) {
    child.stdin.write(op + '\n');
    return (await lines.next()).value;
  }
  await cmd('restore');
  await delay(180);
  const w = await connect(id);
  await cmd('cover');
  await delay(250);
  const frame = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      stop();
      reject(Error('preview timeout'));
    }, 9000);
    const stop = platform.stream(nativeTarget(w), (png, err) => {
      clearTimeout(timer);
      stop();
      if (err) reject(Error(err));
      else resolve(png);
    });
  });
  assert.equal(Buffer.from(frame, 'base64').readUInt32BE(), 0x89504e47);
  console.log('PASS native inventory, protection, readonly, preview');
  const ocr = await platform.native('recognize', { png: frame });
  assert.ok(ocr.regions.some(r => r.text.includes('4729')), 'WGC OCR marker');
  if (process.argv.includes('--preview-only')) {
    child.stdin.end('quit\n');
    await once(child, 'exit');
    return;
  }
  const snap = await ok('snapshot', { include_screenshot: true });
  const btn = snap.elements.find((e) => e.automation_id === 'ok');
  assert.ok(btn?.element_ref);
  assert.ok(snap.elements.some((e) => e.is_password && e.value === undefined));
  const found = await ok('find', { capture_ref: snap.image.capture_ref, text: '4729' });
  assert.ok(found.regions.length, 'OCR marker');
  console.log('PASS target PNG, UIA, password, OCR');
  await ok('click', { element_ref: btn.element_ref });
  await delay(220);
  assert.equal((await cmd('state')).split(' ')[0], '1');
  await cmd('cover');
  await delay(180);
  const shot = await ok('take_screenshot');
  const point = { x: 100, y: 280, capture_ref: shot.image.capture_ref };
  const front = async () => (await d.inventory(s)).windows.find((t) => t.foreground)?.id;
  assert.equal(await front(), cover);
  const initial = (await d.inventory(s)).cursor;
  // Bypass only the JS pre-activation in this child-only regression. The native
  // driver must independently refuse a wheel under the other fixture window.
  const blocker = (await d.inventory(s)).windows.find(t => t.id === cover && t.pid === child.pid);
  assert.ok(blocker && blocker.foreground);
  await assert.rejects(platform.cua(key, 'scroll', {
    pid: child.pid, window_id: id, x: point.x, y: point.y, amount: 1, direction: 'up',
    by: 'line', delivery_mode: 'foreground'
  }), { code: 'driver_refused' });
  assert.equal(await cmd('wheel'), '0 0');
  console.log('PASS driver independently rejected the covered wheel');
  const wheel = await ok('scroll', { ...point, direction: 'up', amount: 1 }, 'foreground');
  await delay(300);
  assert.equal(wheel.delivery, 'foreground');
  assert.equal(await cmd('wheel'), '120 0');
  assert.equal(await front(), cover);
  assert.deepEqual((await d.inventory(s)).cursor, initial);
  console.log('PASS single click, covered wheel, original foreground and pointer');
  await cmd('side');
  await delay(160);
  const drag = await ok('take_screenshot');
  await ok('drag', { capture_ref: drag.image.capture_ref, from_x: 100, from_y: 280,
    to_x: 220, to_y: 280, duration_ms: 320 });
  await delay(200);
  assert.equal((await cmd('state')).split(' ')[2], '120');
  console.log('PASS 120 px drag');
  await cmd('move');
  await delay(180);
  assert.equal((await call('click', point)).code, 'stale_or_invalid_capture');
  await manage(d, s, 'takeover', { ref: w.ref }).catch((e) => {
    if (!e.extra?.taken) throw e;
  });
  assert.equal((await call('press_key', { key: 'a' })).code, 'user_in_control');
  await manage(d, s, 'giveBack', { ref: w.ref });
  policy.data.grants = [];
  policy.data.scope = 'limited';
  assert.equal((await call('click', point)).code, 'window_out_of_scope');
  policy.data.scope = 'full';
  console.log('PASS stale capture, takeover, limited scope');
  const installed = await ok('list', { include_installed: true, app: 'fixture' });
  assert.ok(installed.installed.some((a) => a.bundle_id === 'fixture.exe'));
  console.log('PASS trusted application inventory');
  child.stdin.end('quit\n');
  await once(child, 'exit');
}
async function electron() {
  const profile = path.join(temp, 'electron');
  fs.mkdirSync(profile);
  const env = { ...process.env, PROBE_DATA: profile };
  delete env.ELECTRON_RUN_AS_NODE;
  child = spawn(
    path.resolve('desktop-electron/node_modules/electron/dist/electron.exe'),
    ['--user-data-dir=' + profile, path.resolve('test/2026-12-19_WinComputerProbe/fixture.cjs')],
    { env, windowsHide: true, stdio: 'ignore' }
  );
  async function read(name) {
    const file = path.join(profile, name);
    for (let i = 0; i < 120; i++) {
      if (fs.existsSync(file) && fs.statSync(file).size)
        return JSON.parse(fs.readFileSync(file, 'utf8'));
      await delay(60);
    }
    throw Error(name + ' timeout');
  }
  const ready = await read('ready');
  assert.ok(ready.original && ready.pid === child.pid);
  await connect(ready.h);
  for (const [action, args] of [
    ['press_key', { keys: ['ctrl', 'a'] }],
    ['type', { text: 'UIA-中文' }]
  ]) {
    const snap = await ok('snapshot');
    const edit = snap.elements.find((e) => e.role === 'Edit' && !e.is_password);
    assert.ok(edit?.element_ref);
    const result = await ok(action, { ...args, element_ref: edit.element_ref });
    await delay(350);
    fs.rmSync(path.join(profile, 'audit'), { force: true });
    fs.writeFileSync(path.join(profile, 'do-audit'), '');
    const audit = await read('audit');
    assert.ok(action === 'type' ? audit.exact : audit.selected === 4);
    console.log('PASS Electron', action, result.delivery);
  }
}
try {
  await manage(d, s, 'enabled', { value: true });
  assert.ok((await ok('status')).unlocked, 'desktop locked');
  if (process.argv[2] !== '--electron') await native();
  if (!process.argv.includes('--preview-only') && !process.argv.includes('--native-only')) await electron();
} finally {
  platform.close(key);
  await shutdown();
  fs.rmSync(temp, { force: true, recursive: true, maxRetries: 4 });
}
