import assert from 'node:assert/strict';
import test from 'node:test';
import { setImmediate } from 'node:timers/promises';
import { createAvatarPokes } from '../../static/src/components/asta/avatarPokes.ts';

function setup(t, send = async () => {}) {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const events = [];
  const { record, reset } = createAvatarPokes(async event => {
    events.push(event.count);
    await send(event);
  });
  function poke(n, now, resetAt = 0) {
    for (let i = 0; i < n; i++) record('asta', resetAt, now);
  }
  return { events, poke, reset, clock: t.mock.timers };
}

test('each tap restarts the pause, including at exactly two seconds', async t => {
  const { poke, events, clock } = setup(t);
  poke(11, 0);
  clock.tick(2000);
  poke(1, 2000);
  clock.tick(2000);
  await setImmediate();
  assert.deepEqual(events, [10]);
  clock.tick(1);
  await setImmediate();
  assert.deepEqual(events, [10, 12]);
});

test('a delayed timeout preserves the previous total and serialized delivery', async t => {
  const { promise, resolve } = Promise.withResolvers();
  const { events, poke, clock } = setup(t, () => promise);
  poke(77, 0);
  poke(11, 3000);
  clock.tick(3000);
  await setImmediate();
  assert.deepEqual(events, [10]);
  resolve();
  await setImmediate();
  assert.deepEqual(events, [10, 77, 10, 11]);
});

test('muting or resetting the context cancels a pending total and starts from zero', async t => {
  const { events, poke, reset, clock } = setup(t);
  poke(77, 0);
  await setImmediate();
  reset();
  poke(9, 100);
  clock.tick(3000);
  await setImmediate();
  assert.deepEqual(events, [10]);
  poke(11, 3100);
  await setImmediate();
  poke(1, 3200, 42);
  clock.tick(3000);
  await setImmediate();
  assert.deepEqual(events, [10, 10]);
});

test('muting also discards a total waiting behind an in-flight first notice', async t => {
  const { promise, resolve } = Promise.withResolvers();
  const { events, poke, reset, clock } = setup(t, () => promise);
  poke(11, 0);
  await setImmediate();
  clock.tick(3000);
  reset();
  resolve();
  await setImmediate();
  assert.deepEqual(events, [10]);
});
