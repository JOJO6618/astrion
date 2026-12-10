import assert from 'node:assert/strict';
import test from 'node:test';
import { createAvatarPokes } from '../../static/src/components/asta/avatarPokes.ts';

test('one continuous streak sends 5, 10, and each ten up to 100 in order', async () => {
  const delivered = [];
  const poke = createAvatarPokes(async event => { delivered.push(event); });
  let last;
  const milestones = [5, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100];
  for (let count = 1; count <= 120; count++) {
    const sent = poke('asta', 0, count * 100);
    assert.equal(Boolean(sent), milestones.includes(count));
    last = sent ?? last;
  }
  await last;
  assert.deepEqual(delivered.map(event => event.count), milestones);
  assert.equal(new Set(delivered.map(event => event.streak_id)).size, 1);
});

test('a pause, conversation change or context reset starts another streak', async () => {
  const delivered = [];
  const poke = createAvatarPokes(async event => { delivered.push(event); });
  for (const [conversation, reset, start] of [
    ['old', 0, 0], ['old', 0, 3_000], ['new', 0, 3_500], ['new', 42, 4_000]
  ]) {
    for (let i = 0; i < 4; i++) assert.equal(poke(conversation, reset, start + i * 100), undefined);
    await poke(conversation, reset, start + 400);
  }
  assert.deepEqual(delivered.map(({ conversation_id, context_reset_at, count }) => [conversation_id, context_reset_at, count]), [
    ['old', 0, 5], ['old', 0, 5], ['new', 0, 5], ['new', 42, 5]
  ]);
  assert.equal(new Set(delivered.map(event => event.streak_id)).size, 4);
});
