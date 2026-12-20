import { resolve } from 'node:path';
import { randomUUID } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
const root = resolve('_experiments/cu-mac');
const check = (...args) =>
  JSON.parse(execFileSync(resolve(root, 'Lab'), args, { encoding: 'utf8' }));
const bundle = 'com.apple.TextEdit';
assert.equal(check('inventory').running[bundle].length, 0, 'Refusing an existing TextEdit');
const info = { workspace: 'lab', conversation: randomUUID(), readonly: false, root };
const key = identity(info),
  p = new Platform(resolve('desktop-electron/.cache/computer-use'));
const policy = new Policy(null, async (a) => {
  assert.equal(a.bundle, bundle);
  return 1;
});
policy.probe(info).enabled = true;
policy.update({ scope: 'limited' });
const d = new Controller(p, policy, { update() {}, pointer() {} }),
  s = d.get(key);
const run = async (action, args = {}) => {
  const result = await d.call({ ...info, id: randomUUID(), request: { action, arguments: args } });
  console.log(action, result.code || result.dispatch || result.success);
  assert(result.success, result.code);
  return result;
};
let pid;
try {
  const launched = await run('launch_app', { bundle_id: bundle, files: ['AstrionBench417.txt'] });
  await delay(600);
  const inv = await d.inventory(s);
  const app = inv.apps.find((a) => a.bundle === bundle && a.ref === launched.app_ref);
  const ids = check('inventory').running[bundle];
  assert.equal(ids.length, 1);
  const lab = check('read', String(ids[0]));
  assert(!lab.refused && lab.length > 1000);
  pid = String(ids[0]);
  assert.equal(app?.pid, ids[0]);
  const rows = inv.windows.filter((w) => w.app === app);
  console.log(
    'surfaces',
    rows.map((w) => [
      w.onScreen,
      w.title.includes('AstrionBench417'),
      w.bounds.width,
      w.bounds.height,
      w.owner === key
    ])
  );
  const w = rows.find((w) => w.title.includes('AstrionBench417'));
  assert(w && w.owner === key);
  const window_ref = w.ref;
  await run('connect', { window_ref });
  const selected = await run('select_text', { text: 'Astrion' });
  assert.equal(selected.length, 7);
  await run('run_steps', {
    steps: [
      { action: 'press_key', arguments: { key: 'Right' } },
      { action: 'invoke_menu', arguments: { path: ['编辑', '全选'] } }
    ]
  });
  const measure = () =>
    JSON.parse(execFileSync(resolve(root, 'PrivateBoard'), [pid], { encoding: 'utf8' }));
  assert.equal(measure().AXSelectedTextRangeLength, lab.length);
  await run('select_text', { text: 'Astrion' });
  const snap = await run('snapshot', { include_screenshot: true });
  const x = snap.image.width / snap.window.bounds.width,
    y = snap.image.height / snap.window.bounds.height;
  const beforeCursor = await run('get_cursor_position');
  let duration = 0;
  d.view.drag = (_s, _w, _p, _end, _ratio, ms) => {
    duration = ms;
  };
  await run('drag', {
    capture_ref: snap.image.capture_ref,
    from_x: 20 * x,
    from_y: 52 * y,
    to_x: 128 * x,
    to_y: 52 * y,
    duration_ms: 320
  });
  await delay(300);
  const read = measure();
  console.log('drag', duration, read.AXSelectedTextRange, read.AXSelectedTextRangeLength);
  assert(
    duration === 320 && read.AXSelectedTextRangeLength > 7 && read.AXSelectedTextRangeLength < 80
  );
  const afterCursor = await run('get_cursor_position');
  assert(beforeCursor.x === afterCursor.x && beforeCursor.y === afterCursor.y);
  const beforeScroll = measure();
  await run('scroll', {
    capture_ref: snap.image.capture_ref,
    x: 100 * x,
    y: 115 * y,
    direction: 'down',
    amount: 8
  });
  await delay(550);
  const afterScroll = measure();
  console.log(
    'visible start after scroll',
    beforeScroll.AXVisibleCharacterRange,
    afterScroll.AXVisibleCharacterRange
  );
  assert(afterScroll.AXVisibleCharacterRange > beforeScroll.AXVisibleCharacterRange);
  await run('control_window', { operation: 'minimize' });
  assert.equal(check('read', pid).minimized, true);
  await run('control_window', { operation: 'restore' });
  assert.equal(check('read', pid).minimized, false);
  assert(check('read', pid).length === lab.length);
  assert((await run('quit_app', { app_ref: app.ref })).exited);
} finally {
  p.close(key);
  if (pid && check('inventory').running[bundle].map(String).includes(pid)) check('quit', pid);
  await delay(500);
  console.log('remaining test instances', check('inventory').running[bundle].length);
}
