import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { resolve } from 'node:path';
import { randomUUID } from 'node:crypto';
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { manage } from '../../desktop-electron/src/computer-use/management.js';
const bin = resolve('_experiments/cu-mac/AstrionBenchTarget.app/Contents/MacOS/AstrionBenchTarget');
const p = new Platform(resolve('desktop-electron/.cache/computer-use'));
const policy = new Policy(null, async (app) => {
  assert.equal(app.bundle, 'org.astrion.test.DriverComparison');
  return 1;
});
const ui = { update() {}, closeDisplay() {}, pointer() {}, drag() {} };
const desktop = new Controller(p, policy, ui);
const info = { workspace: 'test', conversation: randomUUID(), readonly: false };
const key = identity(info);
policy.probe(info).enabled = true;
const s = desktop.get(key);
const child = spawn(bin, [], { stdio: ['pipe', 'pipe', 'ignore'] });
const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
async function state() {
  child.stdin.write('state\n');
  return JSON.parse((await lines.next()).value);
}
const packet = (action, args = {}) => ({ action, arguments: args });
async function run(action, args = {}, failure) {
  const r = await desktop.call({ ...info, id: randomUUID(), request: packet(action, args) });
  console.log(action, r.code || r.dispatch || r.success);
  if (failure) assert.equal(r.code, failure);
  else assert(r.success, String(r.error));
  return r;
}
let virtual;
const streams = [];
try {
  const initial = JSON.parse((await lines.next()).value);
  await delay(350);
  const inv = await desktop.inventory(s);
  const target = inv.windows.find(
    (w) =>
      w.pid === child.pid &&
      w.id === initial.window &&
      w.app.path === resolve('_experiments/cu-mac/AstrionBenchTarget.app')
  );
  assert(target && target.app.bundle === 'org.astrion.test.DriverComparison');
  const before = inv.screens.map((d) => d.id);
  const window_ref = target.ref;
  await run('connect', { window_ref });
  const snap = await run('snapshot', { include_screenshot: true });
  const button = snap.elements.find((e) => e.label === 'Increment');
  assert(button && snap.png);
  const click = { element_ref: button.element_ref };
  policy.update({ scope: 'limited' });
  await run('click', click, 'window_out_of_scope');
  assert.equal(policy.config().grants.length, 0);
  policy.update({ scope: 'full' });
  await run('click', click);
  assert.equal((await state()).count, initial.count + 1);
  const pixel = await run('list_displays');
  assert(pixel.displays.some((d) => d.display_kind === 'physical' && d.scale === 2));
  const board = (await run('clipboard_read')).clipboard;
  assert(Array.isArray(board.types));
  const field = async () =>
    (await run('find', { name: 'ProbeText' })).matches.find((e) => e.element_ref).element_ref;
  await run('type', { element_ref: await field(), text: '星河 Astrion 42' });
  assert((await state()).textMatches);
  await run('set_value', { element_ref: await field(), value: 'Alpha' });
  const checked = await run('wait_for', { text: 'Alpha', timeout_ms: 0 });
  assert.equal(checked.condition, 'satisfied');
  const afterBoard = (await run('clipboard_read')).clipboard;
  console.log('clipboard unchanged while typing', board.changeCount === afterBoard.changeCount);
  assert.equal(board.changeCount, afterBoard.changeCount);
  const shifted = await run('set_window_frame', { ...target.bounds, x: target.bounds.x + 6 });
  assert(shifted.verified);
  assert((await run('set_window_frame', target.bounds)).verified);
  const script =
    'for(let i=0;i<2;i++){const f=await desktop("find",{name:"Increment"});desktop("click",{element_ref:f.matches[0].element_ref})}return typeof process';
  const batch = await run('run_script', { script });
  assert.equal(batch.value, 'undefined');
  assert.equal((await state()).count, initial.count + 3);
  const display = await run('virtual_display', {
    operation: 'create',
    width: 1280,
    height: 800,
    scale: 2
  });
  virtual = display.display;
  assert(!before.includes([...desktop.virtual.keys()][0]));
  const move = await run('control_window', {
    operation: 'move_to_display',
    target_display: virtual.display_ref
  });
  assert(move.display_verified);
  await run('click', { capture_ref: snap.image.capture_ref, x: 10, y: 10 }, 'expired_capture');
  const on = await run('snapshot', { include_screenshot: true });
  const f = on.elements.find((e) => e.label === 'Increment').frame;
  const b = on.window.bounds;
  const frames = [0, 0];
  const lease = [...desktop.virtual.values()][0];
  for (const [i, arg] of [
    { id: target.id, pid: child.pid, instance: target.app.instance },
    { screen: lease.id, uuid: lease.uuid }
  ].entries())
    streams.push(
      p.stream(arg, (frame, error) => {
        if (frame) frames[i]++;
        else console.log(i, error);
      })
    );
  for (let i = 0; i < 40 && frames.includes(0); i++) await delay(100);
  await run('click', {
    capture_ref: on.image.capture_ref,
    x: ((f.x + f.w / 2 - b.x) * on.image.width) / b.width,
    y: ((f.y + f.h / 2 - b.y) * on.image.height) / b.height
  });
  await delay(500);
  assert.equal((await state()).count, initial.count + 4);
  console.log('frames', frames);
  assert(frames.every((n) => n > 0));
  streams.splice(0).forEach((stop) => stop());
  const regions = await run('find', { capture_ref: on.image.capture_ref, kind: 'text' });
  assert(regions.regions.length);
  assert.equal(
    (await run('move_pointer', { capture_ref: on.image.capture_ref, x: 25, y: 60 })).real_pointer,
    false
  );
  const screenshot = await run('take_screenshot', { display_ref: virtual.display_ref });
  assert.equal(screenshot.image.width, 2560);
  const handoff = await manage(desktop, s, 'takeover', { ref: window_ref });
  assert(handoff.taken && handoff.returned && handoff.activated);
  await run('press_key', { key: 'Tab' }, 'user_in_control');
  await manage(desktop, s, 'giveBack', { ref: window_ref });
  const flag = (await run('find', { name: 'Flag' })).matches.find((w) => w.element_ref);
  await run('perform_action', { action: 'AXPress', element_ref: flag.element_ref });
  assert((await state()).checked);
  await run('virtual_display', { operation: 'remove', display_ref: virtual.display_ref });
  const after = await desktop.inventory(s);
  assert.deepEqual(
    after.screens.map((d) => d.id),
    before
  );
  console.log(
    'fixture surfaces',
    after.windows
      .filter((w) => w.pid === child.pid)
      .map((w) => [w.id === initial.window, w.onScreen, w.bounds])
  );
  assert.deepEqual(after.windows.find((w) => w.key === target.key).bounds, target.bounds);
  console.log('restored');
  assert.equal((await state()).pid, child.pid);
  assert.equal((await run('force_quit_app', { app_ref: target.app.ref })).exited, true);
  console.log('own fixture stopped');
} finally {
  streams.forEach((stop) => stop());
  p.close(key);
  if (!child.signalCode && child.exitCode === null) child.stdin.end('quit\n');
  for (const lease of desktop.virtual.values()) await lease.close();
}
