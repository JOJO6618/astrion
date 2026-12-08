import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { join } from 'node:path';
import test from 'node:test';
import { COMPLETED, closeServer, createTask, listenOnLoopback, startGatewayFixture, waitFor } from '../2026-11-24_Rust后端/gateway_harness.mjs';

const model = 'fixture/interleaved-fixture';
const opaque = 'fixture-private-reasoning';
const output = [
  { type: 'reasoning', id: 'r1', summary: [{ type: 'summary_text', text: 'R1' }], encrypted_content: opaque },
  { type: 'message', role: 'assistant', id: 't1', phase: 'commentary', content: [{ type: 'output_text', text: 'T1' }] },
  { type: 'reasoning', id: 'r2', summary: [{ type: 'summary_text', text: 'R2' }], encrypted_content: opaque + '2' },
  { type: 'message', role: 'assistant', id: 't2', phase: 'final_answer', content: [{ type: 'output_text', text: 'T2' }] }
];
async function provider(responses = false) {
  const requests = [], release = new Map();
  const server = createServer(async (request, response) => {
    let raw = '';
    for await (const chunk of request) raw += chunk;
    const body = JSON.parse(raw);
    requests.push(body);
    const prompt = JSON.stringify(body[responses ? 'input' : 'messages'].at(-1)?.content);
    const follow = prompt.includes('follow');
    response.writeHead(200, { 'content-type': 'text/event-stream' });
    const cc = (delta, finish_reason = null) => response.write(`data: ${JSON.stringify({ choices: [{ index: 0, delta, finish_reason }] })}\n\n`);
    const event = (type, data = {}) => response.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...data })}\n\n`);
    if (follow) {
      if (responses) {
        event('response.output_text.delta', { item_id: 'follow', output_index: 0, delta: 'follow answer' });
        event('response.completed', { response: { output: [{ type: 'message', role: 'assistant', phase: 'final_answer', content: [{ type: 'output_text', text: 'follow answer' }] }] } });
      } else { cc({ content: 'follow answer' }); cc({}, 'stop'); }
      response.end(responses ? '' : 'data: [DONE]\n\n');
      return;
    }
    if (prompt.includes('retry-fixture') && requests.filter(request => JSON.stringify(request.messages?.at(-1)?.content) === prompt).length === 1) {
      cc({ reasoning_content: 'discarded thinking' });
      cc({ content: 'discarded text' });
      response.end();
      return;
    }
    const textFirst = prompt.includes('text-first');
    const stopReasoning = prompt.includes('stop-reasoning');
    if (responses) {
      for (const [output_index, item] of output.entries()) {
        event('response.output_item.added', { output_index, item: { ...item, content: [], summary: [] } });
        if (item.type === 'reasoning') event('response.reasoning_summary_text.done', { item_id: item.id, output_index, summary_index: 0, text: item.summary[0].text });
        else event('response.output_text.delta', { item_id: item.id, output_index, delta: item.content[0].text });
        event('response.output_item.done', { output_index, item });
      }
      // Delay an old native section until T2 is already streaming.
      event('response.reasoning_summary_text.done', { item_id: 'r1', output_index: 0, summary_index: 1, text: 'late R1' });
    } else {
      if (!textFirst) cc({ reasoning_content: 'R1' });
      cc({ content: 'T1' });
      cc({ reasoning_content: 'R2' });
      if (!stopReasoning) cc({ content: 'T2' });
    }
    await new Promise(resolve => {
      const timer = setTimeout(resolve, 15_000);
      response.once('close', () => { clearTimeout(timer); resolve(); });
      release.set(prompt, () => { clearTimeout(timer); resolve(); });
    });
    release.delete(prompt);
    if (!response.destroyed) {
      if (responses) event('response.completed', { response: { output } });
      else cc({}, 'stop');
      response.end(responses ? '' : 'data: [DONE]\n\n');
    }
  });
  const port = await listenOnLoopback(server);
  return { endpoint: `http://127.0.0.1:${port}/v1/${responses ? 'responses' : 'chat/completions'}`, requests, release, close: () => closeServer(server) };
}
async function fixture(t, responses) {
  const data = await startGatewayFixture(t, { web: true, startMock: () => provider(responses), prepare: async ({ dataDir, mock, workspace }) => {
    await mkdir(join(dataDir, 'config'), { recursive: true });
    await mkdir(join(workspace, '..', 'config'), { recursive: true });
    await writeFile(join(workspace, '..', 'config/providers_catalog.json'), JSON.stringify({ providers: [{ id: 'fixture', protocol_map: { 'interleaved-fixture': responses ? 'responses' : 'chat_completions' } }] }));
    await writeFile(join(dataDir, 'providers.json'), JSON.stringify({ version: 1, providers: { fixture: { catalog_id: 'fixture', base_url: new URL('/v1', mock.endpoint).href, api_key: 'fixture-only', models: [{ id: 'interleaved-fixture' }] } } }));
    await writeFile(join(dataDir, 'personalization.json'), JSON.stringify({ auto_generate_title: false }));
  } });
  const origin = data.gateway.baseUrl;
  const csrf = await fetch(origin + '/api/csrf-token');
  let cookie = csrf.headers.get('set-cookie').split(';', 1)[0];
  const login = await fetch(origin + '/host-login', { method: 'POST', headers: { cookie, origin, 'content-type': 'application/json', 'x-csrf-token': (await csrf.json()).token }, body: '{}' });
  cookie = login.headers.get('set-cookie').split(';', 1)[0];
  const token = (await fetch(origin + '/api/csrf-token', { headers: { cookie } }).then(r => r.json())).token;
  async function browser(path, body) {
    const result = await fetch(origin + path, { method: body ? 'POST' : 'GET', headers: { cookie, origin, 'content-type': 'application/json', 'x-csrf-token': token, 'x-astrion-workspace-id': 'default' }, body: body ? JSON.stringify(body) : undefined });
    const reply = await result.json();
    assert(result.ok, JSON.stringify(reply));
    assert(!JSON.stringify(reply).includes(opaque), 'public replies must not expose opaque reasoning');
    return reply.data;
  }
  return { ...data, browser };
}
const types = (actions) => actions.map(a => a.type);

for (const responses of [false, true]) {
  test(`${responses ? 'Responses' : 'Chat Completions'} Agent/Chat ordered live snapshot, persistence, edit and continuation`, { timeout: 55_000 }, async t => {
    const { gateway, mock, browser } = await fixture(t, responses);
    for (const mode of ['agent', 'chat']) {
      const prompt = `${mode} interleaved`;
      const task = mode === 'agent' ? await createTask(gateway, null, prompt, { thinking_mode: true, run_mode: 'thinking', model_key: model }) : await browser('/api/chat/tasks', { message: prompt, operation_id: `op-${mode}`, model_key: model, thinking_mode: true });
      const id = task.conversationId || task.conversation_id;
      const path = mode === 'agent' ? `/api/conversations/${id}/bootstrap` : `/api/chat/conversations/${id}`;
      const active = await waitFor('four live blocks', async () => { const v = await browser(path); const actions = v.display.messages[0]?.actions; return actions?.length === 4 && actions[3].content === 'T2' && (!responses || actions[0].thinkingSummary === 'late R1') && v; });
      const actions = active.display.messages[0].actions;
      assert.deepEqual(types(actions), ['thinking','text','thinking','text']);
      assert.equal(actions[1].content, 'T1'); assert.equal(actions[3].content, 'T2');
      if (responses) { assert.equal(actions[0].thinkingSummary, 'late R1'); assert.equal(actions[2].thinkingSummary, 'R2'); }
      const next = await browser(path);
      assert.equal(next.display.messages[0].id, active.display.messages[0].id);
      assert.deepEqual(next.display.messages[0].actions.map(a => a.id), actions.map(a => a.id));
      (await waitFor('provider pause', () => [...mock.release.values()][0]))();
      let saved;
      await waitFor('durable response', async () => { const v = await browser(path); saved = (v.messages || v.document.messages).find(m => m.role === 'assistant'); return saved?.display_blocks?.length === 4 && (!v.display.task || !['running','pending','cancel_requested'].includes(v.display.task.status)); });
      assert.equal(saved.content, 'T1T2');
      assert.deepEqual(types(saved.display_blocks), ['thinking','text','thinking','text']);
      assert.deepEqual(saved.display_blocks.map(b => b.id), actions.map(a => a.id));
      if (mode === 'chat') {
        const view = await browser(path);
        await browser(`/api/chat/conversations/${id}/edit`, { operation_id: 'edit-interleaved', message_id: saved.message_id, content: 'T1 editedT2', revision: view.document.metadata.chat.revision });
        const edited = (await browser(path)).document.messages.find(m => m.message_id === saved.message_id);
        assert.equal(edited.display_blocks.filter(b => b.type === 'text').map(b => b.content).join(''), 'T1 editedT2');
      }
      if (mode === 'agent') {
        const follow = await createTask(gateway, id, 'follow', { thinking_mode: true, run_mode: 'thinking', model_key: model });
        await follow.until('follow completion', poll => COMPLETED.has(poll.status));
      } else {
        const follow = await browser('/api/chat/tasks', { conversation_id: id, parent_id: saved.message_id, operation_id: 'follow-chat', message: 'follow', model_key: model, thinking_mode: true });
        await waitFor('follow Chat completion', async () => ['succeeded','completed'].includes((await browser(`/api/chat/tasks/${follow.task_id}`)).status));
      }
      const request = mock.requests.at(-1);
      assert(!JSON.stringify(request).includes('display_blocks'));
      if (responses) {
        const items = request.input.filter(item => item.type === 'reasoning' || item.role === 'assistant');
        assert.deepEqual(items.map(i => i.type), ['reasoning','message','reasoning','message']);
        assert.deepEqual(items.filter(i => i.type === 'message').map(i => i.phase), ['commentary','final_answer']);
        assert.equal(items.filter(i => i.type === 'message').map(i => i.content[0].text).join(''), mode === 'chat' ? 'T1 editedT2' : 'T1T2');
      }
    }
  });
}

test('Agent and Chat stopping during second reasoning/text preserves all received blocks', { timeout: 55_000 }, async t => {
  const { gateway, mock, browser } = await fixture(t, false);
  for (const mode of ['agent','chat']) for (const stopAt of ['reasoning','text']) {
    const prompt = `${mode} stop-${stopAt}`;
    const task = mode === 'agent' ? await createTask(gateway, null, prompt, { thinking_mode: true, run_mode: 'thinking', model_key: model }) : await browser('/api/chat/tasks', { message: prompt, operation_id: prompt, model_key: model, thinking_mode: true });
    const id = task.conversationId || task.conversation_id;
    const path = mode === 'agent' ? `/api/conversations/${id}/bootstrap` : `/api/chat/conversations/${id}`;
    await waitFor('paused stream', () => [...mock.release.keys()].some(key => key.includes(prompt)));
    const count = stopAt === 'reasoning' ? 3 : 4;
    await waitFor('received blocks before cancellation', async () => (await browser(path)).display.messages[0]?.actions.length === count);
    await browser(mode === 'agent' ? `/api/tasks/${task.taskId}/cancel` : `/api/chat/tasks/${task.task_id}/cancel`, {});
    let last;
    const saved = await waitFor('saved stopped response', async () => { const v = last = await browser(path); return (!v.display.task || !['running','pending','cancel_requested'].includes(v.display.task.status)) && (v.messages || v.document.messages).find(m => m.role === 'assistant'); }).catch(error => { throw Error(mode + ' ' + stopAt + ': ' + error.message + ' ' + JSON.stringify(last)); });
    assert.equal(saved.display_blocks.length, count);
    assert.equal(saved.content, stopAt === 'reasoning' ? 'T1' : 'T1T2');
    assert.equal(saved.reasoning_content, 'R1R2');
    assert.equal(saved.metadata.stopped, true);
  }
});

test('text-first streams and failed-attempt resets work in Agent and Chat', { timeout: 55_000 }, async t => {
  const { gateway, mock, browser } = await fixture(t, false);
  for (const mode of ['agent', 'chat']) for (const scenario of ['text-first', 'retry-fixture']) {
    const prompt = `${mode} ${scenario}`;
    const task = mode === 'agent' ? await createTask(gateway, null, prompt, { thinking_mode: true, run_mode: 'thinking', model_key: model }) : await browser('/api/chat/tasks', { message: prompt, operation_id: prompt, model_key: model, thinking_mode: true });
    const id = task.conversationId || task.conversation_id;
    const path = mode === 'agent' ? `/api/conversations/${id}/bootstrap` : `/api/chat/conversations/${id}`;
    const active = await waitFor('successful attempt blocks', async () => {
      const v = await browser(path);
      const actions = v.display.messages[0]?.actions;
      return actions?.at(-1)?.content === 'T2' && v;
    }, 20_000);
    assert.deepEqual(types(active.display.messages[0].actions), scenario === 'text-first' ? ['text','thinking','text'] : ['thinking','text','thinking','text']);
    assert(!JSON.stringify(active.display.messages).includes('discarded'));
    (await waitFor('provider pause', () => [...mock.release.values()][0]))();
    const saved = await waitFor('final successful response', async () => {
      const v = await browser(path);
      return (!v.display.task || v.display.task.status === 'succeeded') && (v.messages || v.document.messages).find(m => m.role === 'assistant');
    });
    assert.equal(saved.content, 'T1T2');
    assert(!JSON.stringify(saved).includes('discarded'));
    if (mode === 'agent' && scenario === 'retry-fixture') {
      await task.until('final task events', poll => COMPLETED.has(poll.status));
      assert(task.events.some(event => event.type === 'stream_reset'));
      const starts = task.events.filter(event => event.type === 'thinking_start');
      assert.notEqual(starts[0].data.block_id, starts[1].data.block_id);
    }
  }
});
