import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { EventEmitter } from 'node:events';
import { PassThrough } from 'node:stream';
import { syncBuiltinESMExports } from 'node:module';
import childProcess from 'node:child_process';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';

function transport(t, receive) {
  const children = [];
  const descriptor = Object.getOwnPropertyDescriptor(process, 'platform');
  Object.defineProperty(process, 'platform', { value: 'darwin' });
  const mock = t.mock.method(childProcess, 'spawn', (file, args, { env }) => {
    const child = Object.assign(new EventEmitter(), {
      pid: 20000 + children.length,
      stdin: new PassThrough(),
      stdout: new PassThrough(),
      exitCode: null,
      lease: env.ASTRION_CU_INPUT_LEASE,
      send(row) {
        this.stdout.write(JSON.stringify(row) + '\n');
      },
      kill() {
        this.exitCode = 0;
        this.stdout.end();
        this.emit('exit');
      }
    });
    children.push(child);
    child.stdin.on('data', (chunk) => receive(child, chunk.toString().trim()));
    return child;
  });
  syncBuiltinESMExports();
  const platform = new Platform('synthetic');
  t.after(() => {
    platform.close('test');
    for (const child of children) if (child.exitCode == null) child.kill();
    mock.mock.restore();
    syncBuiltinESMExports();
    Object.defineProperty(process, 'platform', descriptor);
  });
  return { platform, children };
}

const serverInfo = { version: '0.76.3', astrionMenuFocus: 1, astrionClick: 1, astrionMacInput: 1 };

test('cancel revokes the live driver before the next input pair, waits for release and retires it', async (t) => {
  const entered = Promise.withResolvers();
  const { platform, children } = transport(t, (child, line) => {
    const row = JSON.parse(line);
    if (row.method === 'initialize') child.send({ id: row.id, result: { serverInfo } });
    if (row.method === 'tools/call') {
      assert.ok(fs.existsSync(child.lease));
      if (children.length === 1) entered.resolve({ child, id: row.id });
      else child.send({ id: row.id, result: { structuredContent: { ok: true } } });
    }
  });
  const abort = new AbortController();
  const job = platform.cua('test', 'type_text', { delivery_mode: 'foreground' }, abort.signal);
  const { child, id } = await entered.promise;
  abort.abort();
  assert.equal(fs.existsSync(child.lease), false);
  assert.equal(child.exitCode, null);
  child.send({ id, result: { structuredContent: { ok: true } } });
  await assert.rejects(job, { code: 'cancelled' });
  assert.equal(child.exitCode, 0);
  assert.equal(platform.drivers.size, 0);
  await platform.cua('test', 'type_text', { delivery_mode: 'background' });
  assert.notEqual(children[1].lease, child.lease);
  platform.close('test');
  assert.equal(fs.existsSync(children[1].lease), false);
});

test('a late mouse-down notification after Esc still leaves time for mouse-up', async (t) => {
  const entered = Promise.withResolvers();
  const { platform } = transport(t, (child, line) => {
    const row = JSON.parse(line);
    if (row.method === 'initialize') child.send({ id: row.id, result: { serverInfo } });
    if (row.method === 'tools/call') entered.resolve({ child, id: row.id });
  });
  const abort = new AbortController();
  let notified = false;
  const job = platform.cua(
    'test',
    'click',
    { delivery_mode: 'foreground' },
    abort.signal,
    undefined,
    () => {
      notified = true;
    }
  );
  const { child, id } = await entered.promise;
  const cancelled = assert.rejects(job, { code: 'cancelled' });
  abort.abort();
  child.send({
    method: 'notifications/astrion/click',
    params: { requestId: id, tap: 1, startedAt: Date.now() }
  });
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(notified, false);
  assert.equal(child.exitCode, null);
  child.send({ id, result: { structuredContent: { ok: true } } });
  await cancelled;
  assert.equal(child.exitCode, 0);
});

test('old Mac driver without input cancellation fails during the handshake', async (t) => {
  const { platform } = transport(t, (child, line) => {
    const row = JSON.parse(line);
    assert.equal(row.method, 'initialize');
    child.send({
      id: row.id,
      result: { serverInfo: { ...serverInfo, astrionMacInput: undefined } }
    });
  });
  await assert.rejects(platform.cua('test', 'click', { delivery_mode: 'foreground' }), {
    code: 'driver_version'
  });
});

test('no hover starts before the window is ready and the dispatch guard is armed', async (t) => {
  const events = [];
  const { platform } = transport(t, (child, line) => {
    if (line === 'next') {
      events.push('next');
      child.send({ arrived: true });
    } else {
      assert.equal(JSON.parse(line).op, 'move_pointer');
      events.push('ready');
      child.send({ ready: true });
    }
  });
  const abort = new AbortController();
  const out = await platform.movePointer({}, abort.signal, () => events.push('guard'));
  assert.equal(out.arrived, true);
  assert.deepEqual(events, ['ready', 'guard', 'next']);
  await assert.rejects(
    platform.movePointer({}, abort.signal, () => abort.abort()),
    { code: 'cancelled' }
  );
  assert.deepEqual(events, ['ready', 'guard', 'next', 'ready']);
});
