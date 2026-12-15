import assert from 'node:assert/strict';
import test from 'node:test';
import { setImmediate } from 'node:timers/promises';
import { createAvatarPokes } from '../../static/src/components/asta/avatarPokes.ts';

test('only the tenth poke is sent immediately, followed by one total after a pause', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  for (const count of [5, 9, 10, 11, 77, 100, 666]) {
    const delivered = [];
    const { record } = createAvatarPokes(async event => { delivered.push(event); });
    for (let i = 1; i <= count; i++) {
      const sent = record('asta', 0, i * 100);
      assert.equal(Boolean(sent), i === 10);
      if (sent) await sent;
      t.mock.timers.tick(100);
    }
    t.mock.timers.tick(1900);
    await setImmediate();
    assert.deepEqual(delivered.map(event => event.count), count < 10 ? [] : [10]);
    t.mock.timers.tick(1);
    await setImmediate();
    assert.deepEqual(delivered.map(event => event.count), count < 10 ? [] : count === 10 ? [10] : [10, count]);
    if (count > 10) assert.equal(delivered[0].streak_id, delivered[1].streak_id);
  }
});

test('a pause, conversation change or context reset starts another streak', async () => {
  const delivered = [];
  const { record } = createAvatarPokes(async event => { delivered.push(event); });
  for (const [conversation, reset, start] of [
    ['old', 0, 0], ['old', 0, 3_000], ['new', 0, 4_000], ['new', 42, 5_000]
  ]) {
    for (let i = 0; i < 9; i++) assert.equal(record(conversation, reset, start + i * 100), undefined);
    await record(conversation, reset, start + 900);
  }
  assert.deepEqual(delivered.map(({ conversation_id, context_reset_at, count }) => [conversation_id, context_reset_at, count]), [
    ['old', 0, 10], ['old', 0, 10], ['new', 0, 10], ['new', 42, 10]
  ]);
  assert.equal(new Set(delivered.map(event => event.streak_id)).size, 4);
});
