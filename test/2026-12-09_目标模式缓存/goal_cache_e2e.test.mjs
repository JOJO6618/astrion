import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { join } from 'node:path';
import test from 'node:test';
import {
  COMPLETED, CANCELED, closeServer, createTask, listenOnLoopback, startGatewayFixture, waitFor,
} from '../2026-11-24_Rust后端/gateway_harness.mjs';

const model = 'goal-cache-main';
const goal = 'Read fixture.txt and finish the report';
const reminder = (message) => message.role === 'user' && message.content?.startsWith?.('【目标模式已开启】');
const call = (id, name, args) => ({ index: 0, id, type: 'function', function: { name, arguments: JSON.stringify(args) } });
function reply(response, delta, reason = 'stop') {
  response.write(`data: ${JSON.stringify({ id: 'cache-fixture', model, choices: [{ index: 0, delta, finish_reason: null }] })}\n\n`);
  response.write(`data: ${JSON.stringify({ id: 'cache-fixture', model, choices: [{ index: 0, delta: {}, finish_reason: reason }] })}\n\n`);
  response.end('data: [DONE]\n\n');
}

async function fixture(t, { holdFirst = false } = {}) {
  const main = [], reviews = [], summaries = [];
  let release;
  const f = await startGatewayFixture(t, {
    model, web: true,
    async startMock() {
      const server = createServer(async (request, response) => {
        const chunks = [];
        for await (const piece of request) chunks.push(piece);
        const body = JSON.parse(Buffer.concat(chunks).toString('utf8'));
        response.writeHead(200, { 'Content-Type': 'text/event-stream' });
        response.flushHeaders();
        if (body.model === 'goal-cache-review') {
          reviews.push(body);
          const status = reviews.length === 1 ? 'continue' : 'done';
          reply(response, { tool_calls: [call('verdict', 'report_goal_status', { status, message: `${status} fixture verdict` })] }, 'tool_calls');
        } else if (body.messages.at(-1)?.content?.startsWith('由于当前对话过长')) {
          summaries.push(body);
          reply(response, { content: 'Summary: continue the report.' });
        } else {
          main.push(body);
          const send = () => {
            if (main.length <= 2) reply(response, { tool_calls: [call(`read-${main.length}`, 'read_file', { path: 'fixture.txt', type: 'read' })] }, 'tool_calls');
            else reply(response, { content: 'Report finished.' });
          };
          if (holdFirst && main.length === 1) release = send;
          else send();
        }
      });
      return { endpoint: `http://127.0.0.1:${await listenOnLoopback(server)}/v1/chat/completions`, close: () => closeServer(server) };
    },
    async prepare({ workspace, dataDir, mock }) {
      await writeFile(join(workspace, 'fixture.txt'), 'fixture evidence');
      await mkdir(join(dataDir, 'config'));
      await writeFile(join(dataDir, 'config/custom_models.json'), JSON.stringify({ models: [{
        model_name: 'goal-cache-review', model_id: 'goal-cache-review', url: new URL('/v1', mock.endpoint).href,
        apikey: 'synthetic', reasoning_capability: 'fast',
      }] }));
      await writeFile(join(dataDir, 'personalization.json'), JSON.stringify({
        auto_generate_title: false, goal_review_mode: 'readonly',
        review_agents: { goal_review: { model: 'goal-cache-review', max_rounds: 2 } },
      }));
    },
  });
  await f.gateway.savePersonalization({ auto_generate_title: false, default_work_mode: 'execute' });
  const { conversation_id: conversation } = await f.gateway.createSession();
  const start = () => createTask(f.gateway, conversation, goal, { goal_action: 'start', goal_options: { max_turns: 5, max_tokens: null } });
  return { ...f, conversation, main, reviews, summaries, start, release: () => release() };
}

function assertStableRequests(requests, expectedReminders = 1) {
  for (const body of requests) {
    assert.equal(body.messages.filter(reminder).length, expectedReminders, 'rules must not accumulate on tool/review rounds');
    assert.equal(body.messages[0].role, 'system');
  }
  for (let i = 1; i < requests.length; i++) {
    const previous = requests[i - 1];
    const current = requests[i];
    assert.deepEqual(current.messages.slice(0, previous.messages.length), previous.messages, 'the complete previous request must remain an unchanged prefix');
    assert.deepEqual(current.tools, previous.tools, 'goal continuation must not change the tool definitions');
  }
}

test('goal rules persist once across two tool rounds, review continuation, and a later ordinary task', { timeout: 30_000 }, async (t) => {
  const f = await fixture(t);
  const task = await f.start();
  await task.until('goal completed', (poll) => COMPLETED.has(poll.status));
  assert.equal(f.main.length, 4);
  assert.equal(f.reviews.length, 2);
  assertStableRequests(f.main);
  const index = f.main[0].messages.findIndex(reminder);
  assert.ok(index > 0);
  assert.ok(f.main.slice(1).every((body) => !reminder(body.messages.at(-1))));
  const history = await f.gateway.getSessionHistory(f.conversation);
  const saved = history.messages.filter((message) => message.metadata?.source === 'goal_prompt');
  assert.equal(saved.length, 1);
  assert.equal(saved[0].content, f.main[0].messages[index].content);
  const followup = await createTask(f.gateway, f.conversation, 'Explain the report');
  await followup.until('ordinary followup completed', (poll) => COMPLETED.has(poll.status));
  const restored = f.main.at(-1).messages;
  assert.equal(restored.filter(reminder).length, 1);
  assert.deepEqual(restored[index], f.main[0].messages[index]);
  assert.equal((await f.gateway.getSessionHistory(f.conversation)).messages.filter((message) => message.metadata?.source === 'goal_prompt').length, 1);
});

test('manual goal resume appends one durable rule entry and keeps it fixed on following rounds', { timeout: 30_000 }, async (t) => {
  const f = await fixture(t, { holdFirst: true });
  const first = await f.start();
  await waitFor('first model request', () => f.main.length === 1);
  await f.gateway.cancelTask(first.taskId);
  await first.until('goal paused', (poll) => CANCELED.has(poll.status));
  const task = await createTask(f.gateway, f.conversation, 'Continue', { goal_action: 'continue', goal_options: { max_turns: 5, max_tokens: null } });
  await task.until('resumed goal completed', (poll) => COMPLETED.has(poll.status));
  assertStableRequests(f.main.slice(1), 2);
  const saved = (await f.gateway.getSessionHistory(f.conversation)).messages.filter((message) => message.metadata?.source === 'goal_prompt');
  assert.equal(saved.length, 2);
});

test('queued compression restores rules once and following tool/review requests keep their prefix', { timeout: 30_000 }, async (t) => {
  const f = await fixture(t, { holdFirst: true });
  const task = await f.start();
  await waitFor('first model request', () => f.main.length === 1);
  // Compression is a Web route; use an isolated test session with its CSRF token.
  const origin = f.gateway.baseUrl;
  const cookie = (response) => response.headers.get('set-cookie').split(';', 1)[0];
  const challenge = await fetch(origin + '/api/csrf-token');
  const login = await fetch(origin + '/host-login', {
    method: 'POST', body: '{}', headers: { origin, cookie: cookie(challenge),
      'content-type': 'application/json', 'x-csrf-token': (await challenge.json()).token },
  });
  assert.equal(login.status, 200);
  const session = cookie(login);
  const csrf = await fetch(origin + '/api/csrf-token', { headers: { cookie: session } });
  const response = await fetch(origin + `/api/conversations/${f.conversation}/compress`, {
    method: 'POST', body: '{}', headers: { origin, cookie: session, 'x-astrion-workspace-id': 'default',
      'content-type': 'application/json', 'x-csrf-token': (await csrf.json()).token },
  });
  const queued = await response.json();
  assert.equal(response.status, 202, JSON.stringify(queued));
  assert.equal(queued.data.queued, true);
  f.release();
  await task.until('goal completed after compression', (poll) => COMPLETED.has(poll.status));
  assert.equal(f.summaries.length, 1);
  assert.ok(task.events.some((event) => event.type === 'compression_finished'));
  assertStableRequests(f.main.slice(1));
  assert.ok(f.main[1].messages.some((message) => message.content?.includes?.('Summary: continue the report.')));
  const saved = (await f.gateway.getSessionHistory(f.conversation)).messages.filter((message) => message.metadata?.source === 'goal_prompt');
  assert.equal(saved.length, 2);
  assert.equal(saved.filter((message) => message.metadata.deep_compacted !== true).length, 1);
});
