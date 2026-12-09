import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { join } from 'node:path';
import test from 'node:test';
import {
  WORKSPACE_ID, closeServer, createTask, listenOnLoopback, startGatewayFixture,
} from '../2026-11-24_Rust后端/gateway_harness.mjs';
import { readDocument } from '../2026-11-27_Rust对话格式迁移/fixture.mjs';

const model = 'gpt-budget-fixture';
const modelKey = `budget-responses/${model}`;
const window = 872_000;
const measured = 439_812;
const configuredOutput = 500_000;
const encrypted = 'a'.repeat(1_800_000);
const summary = 'The budget fixture successfully summarized the old turn.';
const initial = 'Remember the initial fixture message.';

async function startMock() {
  const requests = [];
  const server = createServer(async (request, response) => {
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const body = JSON.parse(Buffer.concat(chunks));
    requests.push(body);
    if (body.max_output_tokens < 16) {
      response.writeHead(400, { 'content-type': 'application/json' });
      response.end(JSON.stringify({ error: {
        type: 'invalid_request_error', code: 'integer_below_min_value',
        message: `Expected max_output_tokens >= 16, but got ${body.max_output_tokens}.`,
      } }));
      return;
    }

    const first = requests.length === 1;
    const summarizing = body.input.at(-1).content[0].text.includes('对用户最新输入的响应进度');
    const answer = first ? 'An initial response with encrypted reasoning.' : summarizing ? summary : 'Resumed after summary.';
    const output = [{ type: 'message', role: 'assistant', content: [{ type: 'output_text', text: answer }] }];
    if (first) output.unshift({ type: 'reasoning', summary: [], encrypted_content: encrypted });
    const send = (event) => response.write(`data: ${JSON.stringify(event)}\n\n`);
    response.writeHead(200, { 'content-type': 'text/event-stream' });
    send({ type: 'response.output_text.delta', delta: answer });
    send({ type: 'response.completed', response: { output, usage: { input_tokens: first ? measured : 1000, output_tokens: 20 } } });
    response.end();
  });
  const port = await listenOnLoopback(server);
  return { endpoint: `http://127.0.0.1:${port}/v1`, requests, close: () => closeServer(server) };
}

test('automatic Responses compression budgets the wire input and uses the last measured usage', { timeout: 45_000 }, async (t) => {
  const { gateway, mock, dataDir } = await startGatewayFixture(t, {
    startMock,
    async prepare({ dataDir, mock, workspace }) {
      const writeJson = (path, value) => writeFile(path, JSON.stringify(value));
      await mkdir(join(workspace, 'config'));
      await writeJson(join(workspace, 'config/providers_catalog.json'), { providers: [{
        id: 'budget-fixture', protocol_map: { [model]: 'responses' },
      }] });
      await writeJson(join(dataDir, 'providers.json'), { version: 2, providers: { 'budget-responses': {
        catalog_id: 'budget-fixture', base_url: mock.endpoint, api_key: 'synthetic-budget-key', models: [{
          id: model, context_window: 500_000, max_context_window: window, max_output_tokens: configuredOutput,
        }],
      } } });
      await writeJson(join(dataDir, 'personalization.json'), {
        auto_generate_title: false, auto_deep_compress_enabled: true,
        adaptive_compress_enabled: false, deep_compress_trigger_tokens: 400_000,
      });
    },
  });

  const first = await createTask(gateway, null, initial, { model_key: modelKey });
  await first.until('first response', (row) => row.status === 'succeeded');
  const directory = join(dataDir, 'conversations', WORKSPACE_ID);
  const stored = readDocument(directory, first.conversationId);
  const assistant = stored.messages.find((message) => message.role === 'assistant');
  assert.equal(assistant.metadata.responses_reasoning_items[0].encrypted_content.length, encrypted.length);
  assert.equal(assistant.metadata.responses_output_items[0].encrypted_content.length, encrypted.length);
  assert.equal(stored.token_statistics.current_context_tokens, measured);

  const followup = await createTask(gateway, first.conversationId, 'Continue after the long context.');
  await followup.until('automatic compression and resumed answer', (row) => row.status === 'succeeded');
  assert.equal(mock.requests.length, 3);
  const [, compression, resumed] = mock.requests;
  assert.match(compression.input.at(-1).content[0].text, /对用户最新输入的响应进度/);
  assert.equal(compression.max_output_tokens, window - measured);
  const replayed = compression.input.filter((item) => item.type === 'reasoning');
  assert.equal(replayed.length, 1);
  assert.ok(replayed[0].encrypted_content === encrypted);
  assert.ok(resumed.input.some((item) => item.content?.[0].text.includes(summary)));
  assert.ok(!resumed.input.some((item) => item.type === 'reasoning' || item.content?.[0].text === initial));
  assert.equal(readDocument(directory, first.conversationId).metadata.compression_count, 1);
});
