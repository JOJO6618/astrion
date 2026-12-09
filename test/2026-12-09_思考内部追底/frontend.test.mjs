import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';
import { runInNewContext } from 'node:vm';
import test from 'node:test';
import ts from 'typescript';

const require = createRequire(import.meta.url);
const cache = new Map();
// 只替代与滚动无关的宿主依赖，responseBlocks 用真实实现。
const mocks = new Map([
  [resolve('static/src/app/methods/common.ts'), { debugLog() {} }],
  [resolve('static/src/locales.ts'), { t: (key) => key }],
  [
    resolve('static/src/app/methods/conversation/session.ts'),
    { currentConversationSession: () => 'session', ownsConversationSession: () => true }
  ]
]);

function load(path) {
  path = resolve(path);
  if (cache.has(path)) return cache.get(path);
  const exports = {};
  cache.set(path, exports);
  const source = ts.transpileModule(readFileSync(path, 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  }).outputText;
  const local = (name) =>
    name.startsWith('@/')
      ? resolve(`static/src/${name.slice(2)}.ts`)
      : name.startsWith('.')
        ? resolve(path, '..', `${name}.ts`)
        : null;
  runInNewContext(source, {
    exports,
    require: (name) => (local(name) ? (mocks.get(local(name)) ?? load(local(name))) : require(name)),
    console,
    setTimeout,
    clearTimeout,
    Date,
    Set,
    Map
  });
  return exports;
}

const { aiStreamMethods } = load('static/src/app/methods/taskPolling/aiStream.ts');

function createHost() {
  const calls = [];
  const msg = { actions: [] };
  const host = {
    messages: [msg],
    currentMessageIndex: 0,
    runMode: 'agent',
    thinkingMode: true,
    _summaryToolBatchId: '',
    chatEnsureAssistantMessage: () => msg,
    chatExpandBlock() {},
    chatCollapseBlock() {},
    chatSetThinkingLock() {},
    monitorShowThinking() {},
    monitorShowSpeech() {},
    monitorEndModelOutput() {},
    $forceUpdate() {},
    conditionalScrollToBottom() {},
    scrollThinkingToBottom: (blockId) => calls.push(blockId)
  };
  return { host, calls };
}

const orderedEvent = (extra = {}) => ({
  task_id: 'task',
  response_message_id: 'r',
  block_id: 'b1',
  block_order: 0,
  content: 'thinking text',
  ...extra
});

test('ordered thinking chunk keeps following the inner thinking scroll area', () => {
  const { host, calls } = createHost();
  aiStreamMethods.handleThinkingStart.call(host, orderedEvent({ content: '' }), 1);
  aiStreamMethods.handleThinkingChunk.call(host, orderedEvent(), 2);
  aiStreamMethods.handleThinkingChunk.call(host, orderedEvent({ content: ' more' }), 3);
  // 普通对话思考框是纯文本 + max-height，尺寸到顶后 RO 不再触发，必须逐 chunk 请求。
  assert.deepEqual(calls, ['b1', 'b1']);
});

test('ordered text chunks do not touch the thinking scroll follow', () => {
  const { host, calls } = createHost();
  aiStreamMethods.handleTextStart.call(host, orderedEvent({ content: '' }), 1);
  aiStreamMethods.handleTextChunk.call(host, orderedEvent({ content: 'answer' }), 2);
  assert.deepEqual(calls, []);
});
