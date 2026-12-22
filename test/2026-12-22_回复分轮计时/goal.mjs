import assert from 'node:assert/strict';
import test from 'node:test';

export function registerGoalTimerTest(fixture) {
  test('one goal task with two reviewed replies settles each timer once', { timeout: 30000 }, async (t) => {
    const f = await fixture(t, { reviewStatus: ['continue', 'done'] });
    const task = await f.start();
    await task.until('first answer', () => task.events.some(e => e.type === 'text_chunk'));
    f.release();
    await task.until('two replies completed', row => row.status === 'succeeded');
    assert.equal(f.main.length, 2);
    const events = task.events.filter(e => e.type === 'work_timer_completed');
    const review = task.events.find(e => e.type === 'user_message' && e.data.source === 'goal_review');
    assert.equal(events.length, 2);
    assert.ok(events[0].idx < review.idx && review.idx < events[1].idx);
    const [first, second] = events.map(e => ({ ...e.data.work_timer, message_id: e.data.message_id }));
    assert.notEqual(first.message_id, second.message_id);
    assert.equal(second.message_id, review.data.message_id);
    assert.equal(review.data.metadata.work_timer.started_at, second.started_at);
    assert.equal(first.finished_at, second.started_at);
    const { messages } = await f.gateway.getSessionHistory(f.conversation);
    const timers = messages.filter(m => m.metadata?.work_timer);
    assert.deepEqual(timers.map(m => ({ ...m.metadata.work_timer, message_id: m.message_id })), [first, second]);
  });
}
