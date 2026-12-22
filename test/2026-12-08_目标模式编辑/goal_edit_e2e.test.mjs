import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { join } from 'node:path';
import test from 'node:test';
import { DatabaseSync } from 'node:sqlite';
import { setTimeout as delay } from 'node:timers/promises';
import { registerGoalTimerTest } from '../2026-12-22_回复分轮计时/goal.mjs';
import {
  COMPLETED, CANCELED, closeServer, createTask, listenOnLoopback, startGatewayFixture, waitFor,
} from '../2026-11-24_Rust后端/gateway_harness.mjs';

const model = 'goal-edit-main';
const oldGoal = 'OLD_TARGET: prepare the report';
const newGoal = 'NEW_TARGET: finish the revised report';
const call = (index, id, name, args) => ({ index, id, type: 'function', function: { name, arguments: JSON.stringify(args) } });
function chunk(response, delta, finish_reason = null) {
  response.write(`data: ${JSON.stringify({ id: 'goal-fixture', model, choices: [{ index: 0, delta, finish_reason }] })}\n\n`);
}
function finish(response, reason = 'stop') {
  chunk(response, {}, reason);
  response.end('data: [DONE]\n\n');
}
function verdict(response, status = 'done') {
  chunk(response, { tool_calls: [call(0, 'report', 'report_goal_status', { status, message: `${status} fixture verdict` })] });
  finish(response, 'tool_calls');
}
const isNotice = (message) => message.metadata?.source === 'goal_update';
const noticeEvent = (event) => event.type === 'user_message' && event.data.source === 'goal_update';

async function fixture(t, { first, holdReview = false, reviewStatus = 'done', web = false } = {}) {
  const main = [], reviews = [];
  let firstResponse, reviewResponse, firstClosed = false;
  const f = await startGatewayFixture(t, {
    model, web,
    async startMock() {
      const server = createServer(async (request, response) => {
        const chunks = [];
        for await (const piece of request) chunks.push(piece);
        const body = JSON.parse(Buffer.concat(chunks).toString('utf8'));
        response.writeHead(200, { 'Content-Type': 'text/event-stream' });
        response.flushHeaders();
        if (body.model === 'goal-edit-review') {
          reviews.push(body);
          if (holdReview && reviews.length === 1) reviewResponse = response;
          else verdict(response, Array.isArray(reviewStatus) ? reviewStatus[reviews.length - 1] : reviewStatus);
        } else {
          main.push(body);
          if (main.length === 1) {
            firstResponse = response;
            response.once('close', () => { firstClosed = true; });
            if (first) first(response);
            else chunk(response, { content: 'Old work completed' });
          } else {
            chunk(response, { content: 'Revised work completed' });
            finish(response);
          }
        }
      });
      return { endpoint: `http://127.0.0.1:${await listenOnLoopback(server)}/v1/chat/completions`, close: () => closeServer(server) };
    },
    async prepare({ dataDir, mock }) {
      await mkdir(join(dataDir, 'config'));
      await writeFile(join(dataDir, 'config/custom_models.json'), JSON.stringify({ models: [{
        model_name: 'goal-edit-review', model_id: 'goal-edit-review', url: new URL('/v1', mock.endpoint).href,
        apikey: 'synthetic', reasoning_capability: 'fast',
      }] }));
      await writeFile(join(dataDir, 'personalization.json'), JSON.stringify({
        auto_generate_title: false, goal_review_mode: 'readonly',
        review_agents: { goal_review: { model: 'goal-edit-review', max_rounds: 2 } },
      }));
    },
  });
  await f.gateway.savePersonalization({ auto_generate_title: false, default_work_mode: 'execute', guidance_delivery: 'immediate' });
  const { conversation_id: conversation } = await f.gateway.createSession();
  const progress = async () => (await f.gateway.request(`/api/conversations/${conversation}/running-status`, { method: 'GET' })).data.goal_progress;
  const control = (body) => f.gateway.request(`/api/conversations/${conversation}/goal`, { method: 'POST', body });
  const update = async (overrides = {}) => {
    const state = await progress();
    return control({ action: 'update', run_id: state.run_id, goal_version: state.goal_version ?? 0, goal: newGoal, max_turns: 8, ...overrides });
  };
  const start = () => createTask(f.gateway, conversation, oldGoal, { goal_action: 'start', goal_options: { max_turns: 5, max_tokens: null } });
  return { ...f, conversation, main, reviews, progress, control, update, start,
    release: () => finish(firstResponse), releaseReview: () => verdict(reviewResponse), firstClosed: () => firstClosed };
}

registerGoalTimerTest(fixture);

async function assertNotice(f, task) {
  const history = await f.gateway.getSessionHistory(f.conversation);
  const notices = history.messages.filter(isNotice);
  assert.equal(notices.length, 1, JSON.stringify(history.messages));
  assert.equal(notices[0].role, 'user');
  assert.match(notices[0].content, /NEW_TARGET/);
  assert.equal(notices[0].metadata.starts_work, false);
  assert.equal(notices[0].metadata.is_auto_generated, true);
  assert.equal(task.events.filter(noticeEvent).length, 1);
  assert.equal(task.events.find(noticeEvent).data.message_id, notices[0].message_id);
  return history;
}

test('editing during streaming waits for the full response, keeps task/run, and skips stale review', { timeout: 30_000 }, async (t) => {
  const f = await fixture(t);
  const task = await f.start();
  await task.until('old response text', () => task.events.some((e) => e.type === 'text_chunk'));
  const before = await f.progress();
  const saved = await f.update();
  assert.equal(saved.data.run_id, before.run_id);
  assert.equal(saved.data.task_id, task.taskId);
  assert.equal(saved.data.goal_version, 1);
  await delay(100);
  assert.equal(f.firstClosed(), false);
  assert.equal(f.main.length, 1);
  assert.equal((await f.gateway.getSessionHistory(f.conversation)).messages.filter(isNotice).length, 0);
  f.release();
  await task.until('same task done under revised goal', (poll) => COMPLETED.has(poll.status));
  assert.equal(f.main.length, 2);
  assert.equal(f.reviews.length, 1);
  assert.match(JSON.stringify(f.reviews[0].messages), /NEW_TARGET/);
  assert.match(JSON.stringify(f.main[1].messages), /【目标已修改】/);
  assert.equal((await f.progress()).status, 'done');
  await assertNotice(f, task);
  assert.ok(!task.events.some((e) => e.type === 'stream_reset'));
});

test('editing during an entire tool batch preserves every tool result before the notice', { timeout: 30_000 }, async (t) => {
  const f = await fixture(t, { first(response) {
    chunk(response, { tool_calls: [call(0, 'wait', 'sleep', { seconds: 0.8 }), call(1, 'read', 'read_file', { path: 'fixture.txt', type: 'read' })] });
    finish(response, 'tool_calls');
  } });
  await writeFile(join(f.workspace, 'fixture.txt'), 'tool result');
  const task = await f.start();
  await task.until('sleep tool starts', () => task.events.some((e) => e.type === 'tool_start' && e.data.id === 'wait'));
  await f.update();
  await task.until('tool batch and revised goal complete', (poll) => COMPLETED.has(poll.status));
  const messages = f.main[1].messages;
  const index = messages.findIndex((m) => m.role === 'user' && typeof m.content === 'string' && m.content.includes('【目标已修改】'));
  assert.deepEqual(messages.slice(index - 3, index).map((m) => m.role), ['assistant', 'tool', 'tool']);
  assert.match(messages[index - 2].content, /^OK\nWaited /);
  assert.match(messages[index - 1].content, /^OK\n[\s\S]*\ntool result$/);
  const event = task.events.find(noticeEvent);
  assert.ok(task.events.filter((e) => e.type === 'update_action').every((e) => e.idx < event.idx));
  await assertNotice(f, task);
});

test('editing during review invalidates its old done verdict and continues under the new goal', { timeout: 30_000 }, async (t) => {
  const f = await fixture(t, { first(response) { chunk(response, { content: 'Old completed output' }); finish(response); }, holdReview: true });
  const task = await f.start();
  await waitFor('old review request', () => f.reviews.length === 1);
  assert.equal((await f.progress()).status, 'reviewing');
  await f.update();
  f.releaseReview();
  await task.until('new review completes', (poll) => COMPLETED.has(poll.status));
  assert.equal(f.main.length, 2);
  assert.equal(f.reviews.length, 2);
  assert.match(JSON.stringify(f.reviews[1].messages), /NEW_TARGET/);
  const final = await f.progress();
  assert.equal(final.goal, newGoal);
  assert.equal(final.goal_version, 1);
  assert.equal(final.status, 'done');
  const state = JSON.parse(await readFile(join(f.dataDir, 'goal_states', `${f.conversation}.json`), 'utf8'));
  assert.equal(state.review_history.length, 0);
  await assertNotice(f, task);
});

test('saved edit survives immediate task cancellation and paused editing does not restart work', { timeout: 30_000 }, async (t) => {
  const f = await fixture(t);
  const task = await f.start();
  await task.until('stream begins', () => task.events.some((e) => e.type === 'text_chunk'));
  const before = await f.progress();
  await f.update();
  await f.gateway.cancelTask(task.taskId);
  await task.until('task canceled', (poll) => CANCELED.has(poll.status));
  const paused = await f.progress();
  assert.equal(paused.status, 'paused');
  assert.equal(paused.run_id, before.run_id);
  const pausedHistory = await assertNotice(f, task);
  const timers = pausedHistory.messages.filter(m => m.metadata?.work_timer);
  assert.equal(timers.length, 1);
  assert.equal(timers[0].metadata.work_timer.status, 'completed');
  const edited = await f.update({ goal: 'PAUSED_TARGET', max_turns: 4 });
  assert.equal(edited.data.status, 'paused');
  assert.equal(edited.data.turn_count, paused.turn_count);
  assert.equal(edited.data.turn_baseline, paused.turn_baseline);
  assert.equal(edited.message.source, 'goal_update');
  assert.equal(f.main.length, 1);
  const history = await f.gateway.getSessionHistory(f.conversation);
  assert.equal(history.messages.filter(isNotice).length, 2);
  const repeated = await f.update({ goal: 'PAUSED_TARGET', max_turns: 4 });
  assert.equal(repeated.message, null);
  assert.equal((await f.gateway.getSessionHistory(f.conversation)).messages.filter(isNotice).length, 2);
  const resumed = await createTask(f.gateway, f.conversation, 'Continue', { goal_action: 'continue', goal_options: { max_turns: 4, max_tokens: null } });
  await resumed.until('continued goal done', (poll) => COMPLETED.has(poll.status));
  assert.match(JSON.stringify(f.main.at(-1).messages), /PAUSED_TARGET/);
  assert.equal((await f.progress()).run_id, before.run_id);
});

test('stale edits, invalid input and edits to finished goals are rejected', { timeout: 30_000 }, async (t) => {
  const f = await fixture(t);
  const task = await f.start();
  await waitFor('open request', () => f.main.length === 1);
  await assert.rejects(f.update({ goal: '  ' }), /目标不能为空/);
  await assert.rejects(f.update({ max_turns: 0 }), /max_turns/);
  await assert.rejects(f.update({ run_id: 'obsolete' }));
  const saved = await f.update();
  const unchanged = await f.control({ action: 'update', run_id: saved.data.run_id, goal_version: 1, goal: newGoal });
  assert.equal(unchanged.data.max_turns, 8);
  assert.equal(unchanged.data.goal_version, 1);
  assert.equal(unchanged.message, null);
  await assert.rejects(f.update({ goal_version: 0 }), /目标已被修改/);
  f.release();
  await task.until('finished goal', (poll) => COMPLETED.has(poll.status));
  await assert.rejects(f.update({ goal: 'too late' }), /目标已结束/);
  await assertNotice(f, task);
});

function database(f) {
  return new DatabaseSync(join(f.dataDir, 'conversations/default/conversations.sqlite3'));
}

test('conversation write failure rolls back both goal content and its edit version', { timeout: 30_000 }, async (t) => {
  const f = await fixture(t);
  const task = await f.start();
  await waitFor('open main response', () => f.main.length === 1);
  const before = await f.progress();
  const db = database(f);
  try {
    db.exec("CREATE TRIGGER block_goal_notice BEFORE INSERT ON fields BEGIN SELECT RAISE(ABORT,'fixture storage unavailable'); END;");
    await assert.rejects(f.update(), /fixture storage unavailable/);
    const rolledBack = await f.progress();
    assert.equal(rolledBack.goal, before.goal);
    assert.equal(rolledBack.goal_version, before.goal_version);
    assert.equal(rolledBack.run_id, before.run_id);
    db.exec('DROP TRIGGER block_goal_notice');
    await f.update();
  } finally { db.close(); }
  f.release();
  await task.until('successful edit after rollback', (poll) => COMPLETED.has(poll.status));
  await assertNotice(f, task);
});

test('a full durable notification queue rejects the edit without advancing its version', { timeout: 30_000 }, async (t) => {
  const f = await fixture(t);
  const task = await f.start();
  await waitFor('open main response', () => f.main.length === 1);
  for (let index = 1; index <= 5; index++) await f.update({ goal: `TARGET_${index}` });
  await assert.rejects(f.update({ goal: 'overflow' }));
  assert.equal((await f.progress()).goal_version, 5);
  assert.equal((await f.progress()).goal, 'TARGET_5');
  f.release();
  await task.until('all saved notices consumed', (poll) => COMPLETED.has(poll.status));
  const history = await f.gateway.getSessionHistory(f.conversation);
  assert.equal(history.messages.filter(isNotice).length, 5);
  assert.equal(task.events.filter(noticeEvent).length, 5);
});

test('a persisted but unconsumed notice is recovered once before resumed input after restart', { timeout: 30_000 }, async (t) => {
  const f = await fixture(t, { web: true });
  const task = await f.start();
  await waitFor('open main response', () => f.main.length === 1);
  await f.gateway.cancelTask(task.taskId);
  await task.until('paused', (poll) => CANCELED.has(poll.status));
  await f.update();
  const history = await f.gateway.getSessionHistory(f.conversation);
  const notice = history.messages.find(isNotice);
  // Recreate the exact durable boundary left by a process exit after acceptance:
  // the new goal is saved, while its notice exists only in metadata's queue.
  const db = database(f);
  try {
    db.exec('BEGIN IMMEDIATE');
    db.prepare('DELETE FROM messages WHERE conversation=? AND message_id=?').run(f.conversation, notice.message_id);
    db.prepare('UPDATE conversations SET message_count=message_count-1 WHERE id=?').run(f.conversation);
    const queue = { pending: [], guidance: [{ id: notice.message_id, source: 'goal_update', text: notice.content, notice }], paused: true };
    db.prepare("INSERT INTO fields VALUES(?,'metadata','runtime_message_queue',?) ON CONFLICT(conversation,scope,key) DO UPDATE SET value=excluded.value").run(f.conversation, JSON.stringify(queue));
    db.exec('COMMIT');
  } finally { db.close(); }
  const gateway = await f.restart();
  assert.equal(f.main.length, 1);
  const origin = gateway.baseUrl;
  const cookie = (response) => response.headers.get('set-cookie').split(';', 1)[0];
  const challenge = await fetch(origin + '/api/csrf-token');
  const login = await fetch(origin + '/host-login', {
    method: 'POST', body: '{}', headers: { origin, cookie: cookie(challenge),
      'content-type': 'application/json', 'x-csrf-token': (await challenge.json()).token },
  });
  assert.equal(login.status, 200);
  const response = await fetch(origin + `/api/conversations/${f.conversation}/bootstrap`, {
    headers: { cookie: cookie(login), 'x-astrion-workspace-id': 'default' },
  });
  assert.equal(response.status, 200);
  const snapshot = await response.json();
  assert.deepEqual(snapshot.data.runtime_queue.messages, []);
  const resumed = await createTask(gateway, f.conversation, 'Resume after restart', { goal_action: 'continue', goal_options: { max_turns: 8, max_tokens: null } });
  await resumed.until('resumed task completes', (poll) => COMPLETED.has(poll.status));
  const recovered = await gateway.getSessionHistory(f.conversation);
  assert.equal(recovered.messages.filter(isNotice).length, 1);
  assert.equal(recovered.messages.find(isNotice).message_id, notice.message_id);
  const inputIndex = recovered.messages.findIndex((m) => m.content === 'Resume after restart');
  assert.ok(recovered.messages.findIndex(isNotice) < inputIndex);
  assert.equal(resumed.events.filter(noticeEvent).length, 1);
  assert.match(JSON.stringify(f.main.at(-1).messages), /【目标已修改】/);
  const queue = recovered.metadata.runtime_message_queue;
  assert.ok(!JSON.stringify(queue).includes(notice.message_id));
});
