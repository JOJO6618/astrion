import { test } from 'node:test';
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { setTimeout as wait } from 'node:timers/promises';
import { FloatingPreview } from '../../desktop-electron/src/computer-use/floating-preview.js';
import { captureStream } from '../../desktop-electron/src/computer-use/capture-stream.js';
import { Policy, frameKey } from '../../desktop-electron/src/computer-use/policy.js';

function fixture() {
  const packets = [],
    streams = [];
  const sender = Object.assign(new EventEmitter(), {
    isDestroyed: () => false,
    send: (_, packet) => packets.push(packet)
  });
  const pref = { enabled: true, pip: true };
  const view = new FloatingPreview(
    {
      stream(args, send) {
        const record = { args, send, stopped: 0 };
        streams.push(record);
        return () => record.stopped++;
      }
    },
    { state: () => pref, data: { animation: true } }
  );
  const w = {
    pid: 123456,
    app: { instance: 'a' },
    id: 7,
    key: 'a/7',
    ref: 'ref',
    screen: { scale: 2 },
    bounds: { x: 1, y: 1, width: 150, height: 90 }
  };
  const s = { target: w, current: w.ref, key: 's' };
  view.watch(sender, s, true);
  packets.length = 0;
  return { s, w, packets, streams, sender, view, pref };
}

test('another display invalidates input coordinates without replacing the preview', () => {
  const { s, w, packets, streams, view } = fixture();
  const screens = [{ uuid: 'primary', scale: 2, bounds: w.bounds }];
  const before = frameKey(w, screens);
  const after = frameKey(w, [...screens, { ...screens[0], uuid: 'new' }]);
  assert.notEqual(before, after);
  s.target = { ...w, version: after };
  view.update(s);
  assert.equal(streams.length, 1);
  assert.equal(streams[0].stopped, 0);
  assert(!packets.some((p) => p.type === 'frame'));
  s.target.bounds = { ...w.bounds, width: 300 };
  view.update(s);
  assert.equal(streams.length, 2);
  streams[0].send('late');
  assert(!packets.some((p) => p.type === 'frame'));
  streams[1].send('new');
  assert.equal(packets.at(-1).frame, 'new');
});

test('hold only the newest pending frame and refuse stale ACKs across window changes', () => {
  const { s, w, packets, streams, sender, view } = fixture();
  streams[0].send('one');
  const first = packets[0];
  streams[0].send('two');
  streams[0].send('three');
  assert.equal(packets.length, 1);
  view.ack(sender, first.id);
  assert.deepEqual(
    packets.map((p) => p.frame),
    ['one', 'three']
  );
  const obsolete = packets[1].id;
  s.target = { ...w, key: 'b/9', ref: 'other', id: 9 };
  view.update(s);
  assert(packets.some((p) => p.ref === 'other' && p.frame === null));
  streams[1].send('four');
  streams[1].send('five');
  view.ack(sender, obsolete);
  streams[0].send('old');
  assert.equal(packets.at(-1).frame, 'four');
  view.unwatch(sender);
  assert.equal(streams[1].stopped, 1);
});

test('hidden motion is coalesced, on-screen clicks still wait and cancellation interrupts', async () => {
  const { s, w, packets, sender, view } = fixture();
  const abort = new AbortController();
  view.watch(sender, s, false);
  for (let i = 1; i <= 10; i++) await view.pointer(s, w, { fx: i / 10, fy: 0.6 }, abort.signal);
  assert.equal(packets.length, 0);
  view.watch(sender, s, true);
  assert.equal(packets.length, 1);
  assert.equal(packets[0].x, 1);
  assert.equal(packets[0].ms, 0);
  const start = Date.now();
  const task = view.pointer(s, w, { fx: 0.3, fy: 0.5 }, abort.signal);
  const packet = packets.at(-1);
  assert(packet.seq > packets[0].seq && packet.startedAt >= start);
  assert.equal(packet.fromX, 1);
  view.ack(sender, packet.id);
  await task;
  assert(Date.now() - start >= 170);
  const next = view.pointer(s, w, { fx: 0.4, fy: 0.7 }, abort.signal);
  abort.abort();
  await assert.rejects(next, { code: 'pointer_interrupted' });
  assert.equal(view.waits.size, 0);
});

function fakeHost() {
  const channel = new EventEmitter();
  const child = Object.assign(new EventEmitter(), { exitCode: null, signalCode: null });
  let ended = false;
  child.stdin = {
    end() {
      ended = true;
      child.exitCode = 0;
      child.emit('exit');
      channel.emit('read', Error('EOF'));
    }
  };
  return {
    child,
    get ended() {
      return ended;
    },
    send() {},
    stop() {
      assert.fail('unexpected kill');
    },
    read: () =>
      new Promise((resolve, reject) =>
        channel.once('read', (row) => (row instanceof Error ? reject(row) : resolve(row)))
      ),
    frame: (frame) => channel.emit('read', { frame }),
    error: (code) => channel.emit('read', Object.assign(Error(code), { code }))
  };
}

test('independent streams survive EOF and -3821, permission loss waits for explicit reopen', async () => {
  const platform = {},
    sources = [],
    packets = [];
  const open = () => {
    const io = fakeHost();
    sources.push(io);
    return io;
  };
  const pip = captureStream(platform, open, { id: 1 }, () => {});
  const screen = captureStream(platform, open, { screen: 4 }, (...packet) => packets.push(packet));
  await wait(1);
  assert.equal(sources.length, 1);
  sources[0].frame('first');
  await wait(1);
  sources[1].frame('desktop');
  await platform.starting;
  pip();
  assert(sources[0].ended && !sources[1].ended);
  sources[1].error('stream_stopped_-3821');
  await wait(230);
  assert.deepEqual(packets.at(-1), [null, 'stream_stopped_-3821', true]);
  sources[2].frame('resumed');
  await platform.starting;
  assert.deepEqual(packets.at(-1), ['resumed']);
  sources[2].error('screen_recording_required');
  await wait(230);
  assert.equal(sources.length, 3);
  assert.equal(packets.at(-1)[2], false);
  screen.ensure();
  await wait(1);
  sources[3].frame('reopened');
  await platform.starting;
  screen();
  assert(sources.every((source) => source.ended));
});

test('stop during backoff never starts another helper and user-stop never retries', async () => {
  for (const code of ['stream_stopped_-3821', 'stream_stopped_-3817']) {
    const ios = [];
    const stop = captureStream(
      {},
      () => {
        ios.push(fakeHost());
        return ios.at(-1);
      },
      {},
      () => {}
    );
    await wait(1);
    ios[0].error(code);
    await wait(1);
    if (code.endsWith('3821')) stop();
    await wait(210);
    assert.equal(ios.length, 1);
    stop();
  }
});

test('creation defaults cover ISO times, old conversations and draft overrides', () => {
  const policy = new Policy(null);
  policy.update({ enabled: true });
  const info = {
    workspace: 'a',
    conversation: 'now',
    created: new Date(Date.now() + 500).toISOString()
  };
  assert.equal(policy.probe(info).enabled, true);
  assert.equal(
    policy.probe({ ...info, conversation: 'before', created: '2020-01-01T00:00:00Z' }).enabled,
    false
  );
  const draft = policy.draft('a', false);
  assert.equal(policy.probe({ ...info, conversation: 'draft', draft }).enabled, false);
});
