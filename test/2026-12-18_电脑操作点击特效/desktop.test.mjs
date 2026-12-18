import { test } from 'node:test';
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Policy } from '../../desktop-electron/src/computer-use/policy.js';
import { FloatingPreview } from '../../desktop-electron/src/computer-use/floating-preview.js';
import { input } from '../../desktop-electron/src/computer-use/input.js';

test('fresh and old preferences use rays, selection persists independently of animation and grants', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'cu-effect-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = join(dir, 'computer-use.json');
  assert.equal(new Policy(file).config().clickEffect, 'rays');
  const grants = [{ id: 'kept', owner: '*', name: 'Fixture', bundle: 'test.fixture' }];
  for (const value of [undefined, 'split', 'both', null]) {
    writeFileSync(file, JSON.stringify({ animation: true, grants, clickEffect: value }));
    assert.equal(new Policy(file).config().clickEffect, 'rays');
  }
  const prefs = new Policy(file);
  prefs.update({ clickEffect: 'ring' });
  prefs.update({ clickEffect: 'invalid' });
  const restored = new Policy(file);
  assert.equal(restored.config().clickEffect, 'ring');
  assert.equal(restored.config().animation, true);
  assert.deepEqual(restored.config().grants, grants);
  restored.update({ animation: false });
  assert.equal(restored.config().clickEffect, 'ring');
  restored.update({ clickEffect: 'rays' });
  assert.equal(new Policy(file).config().clickEffect, 'rays');
});

function fixture() {
  const policy = new Policy();
  const w = {
    key: 'fixture/3',
    ref: 'win',
    version: 'v1',
    pid: 12345,
    id: 3,
    app: { instance: 'fixture' },
    bounds: { x: 10, y: 20, width: 200, height: 100 }
  };
  const s = { key: 'one', current: w.ref, target: w, elements: new Map(), captures: new Map() };
  s.elements.set('button', {
    version: w.version,
    actions: ['AXPress', 'AXShowMenu'],
    token: 'tok',
    frame: { x: 40, y: 40, w: 20, h: 20 }
  });
  s.captures.set('frame', {
    window: w.key,
    version: w.version,
    x: 0,
    y: 0,
    width: 200,
    height: 100,
    fullWidth: 200,
    fullHeight: 100
  });
  policy.data.sessions[s.key] = { enabled: true, pip: true };
  const packets = [];
  const sender = Object.assign(new EventEmitter(), {
    isDestroyed: () => false,
    send: (_, packet) => packets.push(packet)
  });
  const platform = {
    stream: () => () => {},
    cua: async (_key, _name, args, _signal, before, onPress) => {
      before();
      for (let tap = 1; tap <= (args.count ?? 1); tap++) onPress?.(tap, 30000 + tap);
      return { data: { effect: 'confirmed' } };
    }
  };
  const view = new FloatingPreview(platform, policy);
  view.watch(sender, s, true);
  const abort = new AbortController();
  const ctx = { s, signal: abort.signal, delivery: 'background', verify() {}, guard() {} };
  const desktop = { view, platform, inventory: async () => ({}), window: () => w };
  const call = (action = 'click', args = {}) =>
    input(desktop, ctx, {}, w, action, { element_ref: 'button', ...args });
  const clicks = () => packets.filter((p) => p.type === 'click');
  return { abort, call, clicks, ctx, packets, platform, policy, s, sender, view, w };
}

test('each native press sends a click packet during the driver call with the live setting and original motion sequence', async () => {
  const f = fixture();
  const pressedAt = [31001, 31002, 31003];
  f.platform.cua = async (_key, _name, args, _signal, before, onPress) => {
    before();
    assert.equal(f.clicks().length, 0);
    assert.equal(args.count, 3);
    assert(!('clickEffect' in args));
    assert.equal(f.view.waits.size, 0);
    for (let tap = 1; tap <= args.count; tap++) {
      onPress?.(tap, pressedAt[tap - 1]);
      assert.equal(f.clicks().length, tap);
      const click = f.clicks().at(-1);
      assert.deepEqual([click.tap, click.count, click.startedAt], [tap, 3, pressedAt[tap - 1]]);
    }
    return { data: { effect: 'unverifiable' } };
  };
  const result = await f.call('click', { count: 3, button: 'right', clickEffect: 'ring' });
  assert.equal(result.verified, false);
  const motion = f.packets.find((packet) => packet.type === 'motion');
  const clicks = f.clicks();
  assert.equal(clicks.length, 3);
  assert.deepEqual(
    clicks.map((click) => click.tap),
    [1, 2, 3]
  );
  assert.deepEqual(
    clicks.map((click) => click.startedAt),
    pressedAt
  );
  assert(clicks.every((click) => click.seq === motion.seq));
  assert(clicks.every((click) => click.id === undefined));
  assert.deepEqual(
    clicks.map((click) => [click.clickEffect, click.count, click.button]),
    [
      ['rays', 3, 'right'],
      ['rays', 3, 'right'],
      ['rays', 3, 'right']
    ]
  );
  f.platform.cua = async (_key, _name, args, _signal, before, onPress) => {
    before();
    for (let tap = 1; tap <= (args.count ?? 1); tap++) onPress?.(tap, 41000 + tap);
    return { data: { effect: 'confirmed' } };
  };
  f.policy.update({ clickEffect: 'ring' });
  await f.call('click', { element_ref: undefined, capture_ref: 'frame', x: 90, y: 10, count: 2 });
  await f.call('perform_action', { action: 'press' });
  await f.call('perform_action', { action: 'show_menu' });
  await f.call('scroll', { direction: 'up' });
  assert.deepEqual(
    f
      .clicks()
      .slice(3)
      .map((click) => [click.clickEffect, click.count, click.tap]),
    [
      ['ring', 2, 1],
      ['ring', 2, 2],
      ['ring', 1, 1]
    ]
  );
});

test('waiting for movement still delivers the press during the driver call and resume never replays it', async () => {
  const f = fixture();
  f.policy.update({ animation: true });
  const pending = f.call();
  const motion = f.packets.at(-1);
  assert.equal(motion.type, 'motion');
  assert.equal(f.clicks().length, 0);
  f.view.ack(f.sender, motion.id);
  assert.equal((await pending).verified, true);
  assert.equal(f.view.waits.size, 0);
  const clicks = f.clicks();
  assert.equal(clicks.length, 1);
  assert.deepEqual(
    [clicks[0].tap, clicks[0].count, clicks[0].clickEffect, clicks[0].startedAt],
    [1, 1, 'rays', 30001]
  );
  assert.equal(clicks[0].seq, motion.seq);
  f.view.watch(f.sender, f.s, false);
  f.view.watch(f.sender, f.s, true);
  assert.equal(f.packets.at(-1).type, 'motion');
  assert.equal(f.clicks().length, 1);
});

test('refusals, missing position, cancellation and stale subscriptions stay silent while post-press failures keep feedback', async () => {
  for (const rejectAt of ['driver', 'recheck']) {
    const f = fixture();
    const refuse = () => {
      throw Error(rejectAt);
    };
    if (rejectAt === 'recheck') f.ctx.verify = refuse;
    else f.platform.cua = refuse;
    await assert.rejects(f.call(), new RegExp(rejectAt));
    assert.equal(f.clicks().length, 0);
  }
  {
    const f = fixture();
    f.platform.cua = async (_key, _name, _args, _signal, before, onPress) => {
      before();
      onPress?.(1, 60001);
      throw Error('after_press');
    };
    await assert.rejects(f.call(), /after_press/);
    assert.equal(f.clicks().length, 1);
    assert.deepEqual(
      [f.clicks()[0].tap, f.clicks()[0].count, f.clicks()[0].startedAt],
      [1, 1, 60001]
    );
  }
  for (const change of ['unlocated', 'cancel', 'resume', 'switch', 'closed']) {
    const f = fixture();
    if (change === 'unlocated') delete f.s.elements.get('button').frame;
    f.platform.cua = async (_key, _name, _args, _signal, before, onPress) => {
      before();
      if (change === 'cancel') f.abort.abort();
      if (change === 'resume') {
        f.view.watch(f.sender, f.s, false);
        f.view.watch(f.sender, f.s, true);
      }
      if (change === 'switch') f.view.watch(f.sender, { ...f.s, key: 'two' }, true);
      if (change === 'closed')
        f.sender.send = () => {
          throw Error('renderer closed');
        };
      if (change === 'unlocated') assert.equal(onPress, undefined);
      else assert.equal(typeof onPress, 'function');
      onPress?.(1, 61001);
      return { data: { effect: 'confirmed' } };
    };
    assert.equal((await f.call()).verified, true);
    assert.equal(f.clicks().length, 0, change);
  }
});
