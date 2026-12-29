import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { join } from 'node:path';
import test from 'node:test';
import { setTimeout as delay } from 'node:timers/promises';
import {
  COMPLETED, closeServer, createTask, listenOnLoopback, startGatewayFixture, waitFor,
} from './gateway_harness.mjs';
import { RESPONSES, startResponsesMock } from './responses_gateway_mock.mjs';

const model = 'guidance-test';
const guidance = '按最新要求继续';

function chunk(response, delta, finishReason = null) {
  const payload = { id: 'guidance-fixture', model, choices: [{ index: 0, delta, finish_reason: finishReason }] };
  response.write(`data: ${JSON.stringify(payload)}\n\n`);
}

function finish(response, reason = 'stop') {
  chunk(response, {}, reason);
  response.end('data: [DONE]\n\n');
}

function call(index, id, name, args) {
  return { index, id, type: 'function', function: { name, arguments: JSON.stringify(args) } };
}

async function fixture(t, firstReply) {
  const requests = [];
  let firstClosed = false;
  let firstResponse;
  const { gateway, workspace } = await startGatewayFixture(t, {
    model,
    async startMock() {
      const server = createServer(async (request, response) => {
        const body = [];
        for await (const piece of request) body.push(piece);
        const payload = JSON.parse(Buffer.concat(body).toString('utf8'));
        requests.push(payload);
        response.writeHead(200, { 'Content-Type': 'text/event-stream' });
        response.flushHeaders();
        if (requests.length === 1) {
          response.once('close', () => { firstClosed = true; });
          firstResponse = response;
          firstReply(response);
        } else {
          chunk(response, { content: '继续后的回复' });
          finish(response);
        }
      });
      const port = await listenOnLoopback(server);
      return { endpoint: `http://127.0.0.1:${port}/v1/chat/completions`, close: () => closeServer(server) };
    },
  });
  await gateway.savePersonalization({ auto_generate_title: false, default_work_mode: 'execute' });
  const { conversation_id: conversation } = await gateway.createSession();
  return { gateway, workspace, conversation, requests, firstClosed: () => firstClosed, release: () => finish(firstResponse) };
}

function guidanceEvent(event) {
  return event.type === 'user_message' && event.data.runtime_guidance_original === guidance;
}

async function verifyStreamingGuidance(t, beforeOutput) {
  const { gateway, conversation, requests, firstClosed } = await fixture(t, (response) => {
    if (beforeOutput) return;
    chunk(response, { reasoning_content: '应该丢弃的思考' });
    chunk(response, { content: '应该丢弃的正文' });
    chunk(response, { tool_calls: [call(0, 'abandoned', 'read_file', { path: 'guidance-fixture.txt', type: 'read' })] });
  });
  await gateway.savePersonalization({ guidance_delivery: 'immediate' });
  const task = await createTask(gateway, conversation, '开始流式输出', { thinking_mode: true, run_mode: 'thinking' });
  if (beforeOutput) {
    await waitFor('the open upstream request', () => requests.length === 1);
  } else {
    await task.until('the preparing tool in the still-open model response', () =>
      task.events.some(({ type }) => type === 'tool_preparing'));
    assert.ok(task.events.some(({ type }) => type === 'text_chunk'));
    assert.ok(task.events.some(({ type }) => type === 'thinking_chunk'));
  }
  await gateway.sendGuidance(task.taskId, guidance);
  await task.until('the same task to finish after steering', (poll) => COMPLETED.has(poll.status));
  await waitFor('the interrupted provider stream to close', firstClosed);

  assert.equal(requests.length, 2);
  const wire = requests[1].messages.filter(({ role }) => role !== 'system');
  assert.deepEqual(wire.map(({ role }) => role), ['user', 'user', 'user']);
  assert.match(wire[0].content, /^<astrion_context>/);
  assert.deepEqual(wire.slice(1).map(({ content }) => content), ['开始流式输出', guidance]);
  const reset = task.events.find(({ type }) => type === 'stream_reset');
  const injected = task.events.filter(guidanceEvent);
  assert.equal(reset.data.reason, 'guidance');
  assert.equal(reset.data.has_output, !beforeOutput);
  assert.equal(injected.length, 1);
  assert.equal(injected[0].data.starts_work, false);
  assert.equal(task.events.filter(({ type }) => type === 'work_timer_completed').length, 1);
  assert.ok(reset.idx < injected[0].idx);
  assert.ok(injected[0].idx < task.events.filter(({ type }) => type === 'api_request_start').at(-1).idx);
  assert.ok(!task.events.some(({ type }) => type === 'tool_start' || type === 'task_stopped'));
  const history = await gateway.getSessionHistory(conversation);
  assert.equal(history.messages[0].metadata.message_source, 'initial_context');
  assert.deepEqual(history.messages.slice(1).map(({ role }) => role), ['user', 'user', 'assistant']);
  assert.equal(history.messages.at(-1).content, '继续后的回复');
}

test('immediate guidance drops reasoning, text and preparing calls for the interrupted request', { timeout: 30_000 },
  (t) => verifyStreamingGuidance(t, false));

test('immediate guidance can preempt a request before its first chunk', { timeout: 30_000 },
  (t) => verifyStreamingGuidance(t, true));

test('immediate guidance preserves finished tools, cancels an active wait and skips later calls', { timeout: 30_000 }, async (t) => {
  const { gateway, workspace, conversation, requests } = await fixture(t, (response) => {
    chunk(response, { tool_calls: [
      call(0, 'completed', 'read_file', { path: 'guidance-fixture.txt', type: 'read' }),
      call(1, 'interrupted', 'sleep', { seconds: 30 }),
      call(2, 'skipped', 'read_file', { path: 'guidance-fixture.txt', type: 'read' }),
    ] });
    finish(response, 'tool_calls');
  });
  await writeFile(join(workspace, 'guidance-fixture.txt'), 'completed result');
  await gateway.savePersonalization({ guidance_delivery: 'immediate' });
  const task = await createTask(gateway, conversation, '运行一批工具');
  await task.until('the active sleep tool', () => task.events.some(({ type, data }) =>
    type === 'tool_start' && data.id === 'interrupted'));
  await gateway.sendGuidance(task.taskId, guidance);
  await task.until('the task to continue without waiting 30 seconds', (poll) => COMPLETED.has(poll.status));

  assert.equal(requests.length, 2);
  const tail = requests[1].messages.slice(-5);
  assert.deepEqual(tail.map(({ role }) => role), ['assistant', 'tool', 'tool', 'tool', 'user']);
  assert.deepEqual(tail[0].tool_calls.map(({ id }) => id), ['completed', 'interrupted', 'skipped']);
  assert.match(tail[1].content, /^OK\n[\s\S]*completed result/);
  assert.match(tail[2].content, /error_code: interrupted_by_guidance/);
  assert.match(tail[3].content, /error_code: skipped_by_guidance/);
  const history = await gateway.getSessionHistory(conversation);
  const raw = history.messages.filter(m => m.role === 'tool').map(m => JSON.parse(m.content));
  assert.equal(raw[0].success, true);
  assert.equal(raw[0].content, 'completed result');
  assert.equal(raw[1].error_code, 'interrupted_by_guidance');
  assert.equal(raw[2].error_code, 'skipped_by_guidance');
  assert.match(tail[4].content, new RegExp(guidance));
  const user = task.events.find(guidanceEvent);
  assert.equal(user.data.starts_work, false);
  const updates = task.events.filter(({ type }) => type === 'update_action');
  assert.deepEqual(updates.map(({ data }) => data.id), ['completed', 'interrupted', 'skipped']);
  assert.ok(updates.at(-1).idx < user.idx);
  assert.ok(!task.events.some(({ type, data }) => type === 'tool_start' && data.id === 'skipped'));
});

test('immediate guidance waits for a foreground process to stop and preserves its output', {
  timeout: 30_000, skip: process.platform === 'win32',
}, async (t) => {
  const { gateway, workspace, conversation, requests } = await fixture(t, (response) => {
    chunk(response, { tool_calls: [call(0, 'foreground', 'run_command', {
      command: 'printf partial-output; printf started > started.txt; sleep 30; printf finished > finished.txt',
      timeout: 35,
      modified_files: ['started.txt', 'finished.txt'],
      request_full_access: true,
      full_access_reason: 'Run this fixture command in its isolated workspace',
    })] });
    finish(response, 'tool_calls');
  });
  await gateway.savePersonalization({ guidance_delivery: 'immediate', default_permission_mode: 'unrestricted' });
  const task = await createTask(gateway, conversation, '运行可停止的前台命令');
  await task.until('approval for the foreground fixture command', () =>
    task.events.some(({ type }) => type === 'tool_approval_required'));
  const { approval_id: approval } = task.events.find(({ type }) => type === 'tool_approval_required').data.approval;
  assert.equal((await gateway.decideApproval(approval, 'approved')).status, 'approved');
  await waitFor('the foreground process to write its start marker', async () => {
    const result = await readFile(join(workspace, 'started.txt'), 'utf8').catch(() => false);
    if (result) return result;
    const poll = await gateway.pollTask(task.taskId, task.offset);
    const failed = poll.events.find(({ type, data }) => type === 'update_action' && data.status === 'failed');
    assert.equal(failed, undefined, JSON.stringify(failed?.data.result));
    return false;
  });
  await gateway.sendGuidance(task.taskId, guidance);
  await task.until('foreground interruption to continue the task', (poll) => COMPLETED.has(poll.status));

  const tool = requests[1].messages.at(-2);
  assert.equal(tool.tool_call_id, 'foreground');
  assert.match(tool.content, /partial-output/);
  const history = await gateway.getSessionHistory(conversation);
  const result = JSON.parse(history.messages.find(m => m.tool_call_id === 'foreground').content);
  assert.equal(task.events.find(guidanceEvent).data.starts_work, false);
  assert.equal(result.status, 'cancelled');
  assert.equal(result.error_code, 'interrupted_by_guidance');
  assert.match(result.output, /partial-output/);
  await assert.rejects(readFile(join(workspace, 'finished.txt')), { code: 'ENOENT' });
});

test('immediate guidance expires a pending tool approval before continuing', { timeout: 30_000 }, async (t) => {
  const { gateway, workspace, conversation, requests } = await fixture(t, (response) => {
    chunk(response, { tool_calls: [call(0, 'awaiting-approval', 'write_file', {
      file_path: 'requires-approval.txt', content: 'should stay unwritten',
    })] });
    finish(response, 'tool_calls');
  });
  await gateway.savePersonalization({ guidance_delivery: 'immediate', default_permission_mode: 'approval' });
  const task = await createTask(gateway, conversation, '建议写入一个文件');
  await task.until('the pending write approval', () => task.events.some(({ type }) => type === 'tool_approval_required'));
  const { approval_id: approval } = task.events.find(({ type }) => type === 'tool_approval_required').data.approval;
  await gateway.sendGuidance(task.taskId, guidance);
  await task.until('the task to continue with the cancelled approval', (poll) => COMPLETED.has(poll.status));

  const output = requests[1].messages.at(-2);
  assert.match(output.content, /error_code: interrupted_by_guidance/);
  assert.equal(task.events.find(guidanceEvent).data.starts_work, false);
  assert.equal((await gateway.decideApproval(approval, 'approved')).status, 'expired');
  await assert.rejects(readFile(join(workspace, 'requires-approval.txt')), { code: 'ENOENT' });
});

test('default guidance waits for the current response and keeps it in history', { timeout: 30_000 }, async (t) => {
  const { gateway, conversation, requests, release } = await fixture(t, (response) => {
    chunk(response, { content: '正常完成的正文' });
  });
  const task = await createTask(gateway, conversation, '按原路径运行');
  await task.until('the first streaming text', () => task.events.some(({ type }) => type === 'text_chunk'));
  await gateway.sendGuidance(task.taskId, guidance);
  await delay(100);
  const pending = await gateway.pollTask(task.taskId, task.offset);
  assert.equal(pending.status, 'running');
  assert.equal(requests.length, 1);
  assert.ok(!pending.events.some((event) => event.type === 'stream_reset' || guidanceEvent(event)));
  release();
  await task.until('guidance after the model response', (poll) => COMPLETED.has(poll.status));
  assert.equal(requests.length, 2);
  assert.equal(requests[1].messages.at(-2).content, '正常完成的正文');
  assert.equal(task.events.filter(guidanceEvent).length, 1);
  const next = task.events.find(guidanceEvent);
  assert.equal(next.data.starts_work, true);
  assert.equal(next.data.metadata.work_timer.status, 'working');
  const timers = task.events.filter(({ type }) => type === 'work_timer_completed');
  assert.equal(timers.length, 2);
  assert.ok(timers[0].idx < next.idx && next.idx < timers[1].idx);
  assert.equal(timers[1].data.message_id, next.data.message_id);
  assert.notEqual(timers[0].data.message_id, timers[1].data.message_id);
  assert.ok(!task.events.some(({ type }) => type === 'stream_reset'));
});

test('Responses guidance keeps the completed tool exchange while replacing the next response', { timeout: 30_000 }, async (t) => {
  const { gateway, mock } = await startGatewayFixture(t, {
    model: RESPONSES.model, apiKey: RESPONSES.apiKey, startMock: startResponsesMock,
    prepare: ({ workspace }) => writeFile(join(workspace, RESPONSES.toolArguments.path), RESPONSES.fileContent),
  });
  await gateway.savePersonalization({ auto_generate_title: false, guidance_delivery: 'immediate' });
  const { conversation_id: conversation } = await gateway.createSession();
  const task = await createTask(gateway, conversation, RESPONSES.firstPrompt);
  await task.until('the partial Responses continuation', () => task.events.some(({ type, data }) =>
    type === 'text_chunk' && data.content === RESPONSES.answerStart));
  await gateway.sendGuidance(task.taskId, guidance);
  await task.until('the replacement Responses request to complete', (poll) => COMPLETED.has(poll.status));

  assert.equal(mock.requests.length, 3);
  assert.deepEqual(mock.errors, []);
  const next = mock.requests.at(-1).body.input;
  assert.ok(next.some((item) => item.type === 'function_call_output' && item.call_id === RESPONSES.callId));
  assert.match(JSON.stringify(next.at(-1)), new RegExp(guidance));
  assert.ok(!JSON.stringify(next).includes(RESPONSES.answerStart));
});
