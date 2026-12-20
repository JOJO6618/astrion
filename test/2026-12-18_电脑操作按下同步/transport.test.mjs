import { test } from 'node:test';
import assert from 'node:assert/strict';
import childProcess from 'node:child_process';
import { syncBuiltinESMExports } from 'node:module';
import { EventEmitter } from 'node:events';
import { PassThrough } from 'node:stream';
import { setImmediate as flush } from 'node:timers/promises';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
import { Policy } from '../../desktop-electron/src/computer-use/policy.js';
import { FloatingPreview } from '../../desktop-electron/src/computer-use/floating-preview.js';
import { input } from '../../desktop-electron/src/computer-use/input.js';

// Hold the final reply at the native pipe. Exercise the real desktop request,
// permission guard, message parser and preview subscriber together.
function pipe(t, { support = 1, hidden = false } = {}) {
  // These pipe messages model the macOS press-notification extension only.
  const original = Object.getOwnPropertyDescriptor(process, 'platform');
  Object.defineProperty(process, 'platform', { value: 'darwin' });
  t.after(() => Object.defineProperty(process, 'platform', original));
  const child = Object.assign(new EventEmitter(), {
    stdin: new PassThrough(),
    stdout: new PassThrough(),
    exitCode: null,
    kill() {
      this.stdout.end();
      this.emit('exit');
    }
  });
  const spawn = t.mock.method(childProcess, 'spawn', () => child);
  syncBuiltinESMExports();
  const send = (row) => child.stdout.write(JSON.stringify({ jsonrpc: '2.0', ...row }) + '\n');
  const call = Promise.withResolvers();
  let guards = 0;
  child.stdin.on('data', (line) => {
    const row = JSON.parse(line);
    if (row.method === 'initialize') {
      send({
        id: row.id,
        result: { serverInfo: { version: '0.76.3', astrionMenuFocus: 1, astrionClick: support, astrionMacInput: 1 } }
      });
    }
    if (row.method === 'tools/call') call.resolve({ ...row, guards });
  });
  const platform = new Platform('fixture-only');
  platform.stream = () => () => {};
  const policy = new Policy();
  const view = new FloatingPreview(platform, policy);
  const w = {
    pid: 1703,
    id: 5,
    ref: 'w',
    key: 'fixture',
    version: 'a',
    app: { instance: 'app' },
    bounds: { x: 0, y: 0, width: 180, height: 120 }
  };
  const s = {
    key: 'session',
    current: w.ref,
    target: w,
    elements: new Map([
      ['press', { version: w.version, token: 'button', frame: { x: 10, y: 12, w: 40, h: 30 } }]
    ])
  };
  policy.data.sessions[s.key] = { enabled: true, pip: true };
  const clicks = [];
  const sender = Object.assign(new EventEmitter(), {
    isDestroyed: () => false,
    send(_name, packet) {
      if (packet.type === 'click') clicks.push(packet);
    }
  });
  view.watch(sender, s, !hidden);
  const ctx = {
    s,
    delivery: 'background',
    signal: new AbortController().signal,
    guard() {
      guards++;
    },
    verify() {}
  };
  const desktop = { platform, view, inventory: async () => ({}), window: () => w };
  const start = (count = 1) =>
    input(desktop, ctx, {}, w, 'click', { element_ref: 'press', count, button: 'left' });
  const press = (requestId, tap, startedAt) =>
    send({ method: 'notifications/astrion/click', params: { requestId, tap, startedAt } });
  t.after(() => {
    platform.close(s.key);
    spawn.mock.restore();
    syncBuiltinESMExports();
  });
  return { platform, s, call: call.promise, clicks, start, press, send };
}

test(
  'press notifications reach the preview while the RPC is pending, with no scheduled extra taps',
  { timeout: 3000 },
  async (t) => {
    const f = pipe(t);
    let replied = false;
    const pending = f.start(3).then((result) => {
      replied = true;
      return result;
    });
    const { id, params, guards } = await f.call;
    assert.equal(guards, 1);
    assert.equal(params._meta['astrion/click-v1'], id);
    assert(!('_meta' in params.arguments));
    assert.equal(f.clicks.length, 0);
    const stamp = Date.now();
    f.press(id + 1, 1, stamp);
    f.press(id, 2, stamp);
    f.press(id, 1, null);
    await flush();
    assert.equal(f.clicks.length, 0);
    for (const tap of [1, 2, 3]) {
      f.press(id, tap, stamp + tap);
      f.press(id, tap, stamp + tap);
      await flush();
      assert.equal(f.clicks.length, tap);
      assert.equal(f.clicks.at(-1).tap, tap);
      assert.equal(f.clicks.at(-1).startedAt, stamp + tap);
      assert.equal(replied, false);
    }
    f.press(id, 4, stamp + 4);
    f.send({ id, result: { structuredContent: { effect: 'confirmed' } } });
    assert.equal((await pending).verified, true);
    assert.equal(f.clicks.length, 3);
  }
);

test('driver refusal before a down is quiet, a late error neither retracts nor retries the press', async (t) => {
  const f = pipe(t);
  const pending = f.start();
  const { id } = await f.call;
  const refuse = (id) =>
    f.send({ id, result: { isError: true, structuredContent: { reason: 'user_busy' } } });
  refuse(id);
  await assert.rejects(pending, { code: 'driver_refused' });
  assert.equal(f.clicks.length, 0);
  const second = f.start();
  await flush();
  f.press(id, 1, Date.now());
  f.press(id + 1, 1, Date.now());
  await flush();
  assert.equal(f.clicks.length, 1);
  f.send({ id: id + 1, result: { isError: true, structuredContent: { reason: 'unverified' } } });
  await assert.rejects(second, { code: 'driver_refused' });
  assert.equal(f.clicks.length, 1);
});

test('a hidden preview does not subscribe or synthesize a press on a successful reply', async (t) => {
  const f = pipe(t, { hidden: true });
  const pending = f.start();
  const { id, params } = await f.call;
  assert(!params._meta?.['astrion/click-v1']);
  f.press(id, 1, Date.now());
  f.send({ id, result: { structuredContent: { effect: 'confirmed' } } });
  await pending;
  assert.equal(f.clicks.length, 0);
});

test('version handshake rejects a stale driver before the first click', async (t) => {
  const f = pipe(t, { support: 0 });
  await assert.rejects(f.start(), { code: 'driver_version' });
  assert.equal(f.clicks.length, 0);
});
