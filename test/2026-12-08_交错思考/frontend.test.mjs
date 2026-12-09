import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';
import { runInNewContext } from 'node:vm';
import test from 'node:test';
import ts from 'typescript';
import { reactive } from 'vue';

const require = createRequire(import.meta.url);
const cache = new Map();
function load(path) {
  path = resolve(path);
  if (cache.has(path)) return cache.get(path);
  const exports = {};
  cache.set(path, exports);
  const source = ts.transpileModule(readFileSync(path, 'utf8'), { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  const local = (name) => name.startsWith('@/') ? load(`static/src/${name.slice(2)}.ts`) : name.startsWith('.') ? load(resolve(path, '..', `${name}.ts`)) : require(name);
  runInNewContext(source, { exports, require: local, console, setTimeout, clearTimeout, Date, Set, Map });
  return exports;
}
const { applyResponseBlock, applyResponseSummary, responseBlockActions } = load('static/src/utils/responseBlocks.ts');
const { toDisplayMessages } = load('static/src/chat/display.ts');
const values = (value) => JSON.parse(JSON.stringify(value));
function event(msg, id, kind, phase, content = '', order = 0, extra = {}) {
  return applyResponseBlock(msg, { response_message_id: 'r', block_id: id, block_order: order, content, full_content: content, ...extra }, kind, phase, order);
}

test('thinking/text alternate; old summary and end never steal active block', () => {
  const msg = { actions: [] };
  for (const [order, [id, kind]] of [['r1','thinking'],['t1','text'],['r2','thinking'],['t2','text']].entries()) {
    event(msg, id, kind, 'start', '', order);
    event(msg, id, kind, 'chunk', id.toUpperCase(), order);
    if (id !== 't2') event(msg, id, kind, 'end', id.toUpperCase(), order);
  }
  applyResponseSummary([msg], { response_message_id: 'r', block_id: 'r2', generation: 'r2', revision: 1, summary: 'new summary' });
  applyResponseSummary([msg], { response_message_id: 'r', block_id: 'r1', generation: 'r1', revision: 2, summary: 'late old summary' });
  applyResponseSummary([msg], { response_message_id: 'r', block_id: 'r1', generation: 'r1', revision: 1, summary: 'stale' });
  assert.equal(msg.actions[0].thinkingSummary, 'late old summary');
  assert.equal(msg.actions[2].thinkingSummary, 'new summary');
  assert.equal(event(msg, 'r1', 'thinking', 'end', 'R1').isActive, false);
  assert.equal(msg.currentStreamingType, 'text');
  assert.equal(msg.activeContentBlockId, 't2');
  event(msg, 't2', 'text', 'end', 'T2');
  assert.deepEqual(values(msg.actions.map(a => a.content)), ['R1','T1','R2','T2']);
});

test('late provider item inserts in output order and snapshot hydration keeps block IDs', () => {
  const msg = { actions: [] };
  event(msg, 't1', 'text', 'start', '', 1);
  event(msg, 't1', 'text', 'chunk', 'text', 1);
  const state = JSON.parse(JSON.stringify(msg));
  delete state.activeContentBlockId;
  event(state, 'r1', 'thinking', 'start', '', 0, { streaming: false });
  event(state, 'r1', 'thinking', 'chunk', 'late', 0);
  event(state, 'r1', 'thinking', 'end', 'late', 0);
  event(state, 't1', 'text', 'chunk', ' next', 1);
  assert.deepEqual(values(state.actions.map(a => a.id)), ['r1','t1']);
  assert.equal(state.currentStreamingType, 'text');
  assert.equal(state.actions[1].content, 'text next');
});

test('a new response block stays streaming in Vue reactive state', () => {
  const message = reactive({ actions: [] });
  const markdown = '```js\nconst answer = 42;';
  event(message, 'reasoning', 'thinking', 'start');
  event(message, 'reasoning', 'thinking', 'chunk', 'Thinking');
  assert.equal(message.actions[0].streaming, true);

  event(message, 'body', 'text', 'start', '', 1);
  event(message, 'body', 'text', 'chunk', markdown, 1);
  assert.deepEqual(values(message.actions.map(action => action.streaming)), [false, true]);
  assert.equal(message.activeContentBlockId, 'body');
  assert.equal(message.actions[1].content, markdown);

  event(message, 'body', 'text', 'end', `${markdown}\n\`\`\``, 1);
  assert.equal(message.actions[1].streaming, false);
  assert.equal(message.activeContentBlockId, null);
});

test('show_html frozen text is not replaced by entire block full_content', () => {
  const msg = { actions: [] };
  const html = '<show_html ratio="1:1" js="off"><div>fixture</div></show_html>';
  event(msg, 't1', 'text', 'start');
  event(msg, 't1', 'text', 'chunk', html);
  event(msg, 't1', 'text', 'chunk', 'after');
  event(msg, 't1', 'text', 'end', html + 'after');
  assert.deepEqual(values(msg.actions.map(a => a.content)), [html, 'after']);
  event(msg, 'r2', 'thinking', 'start', '', 2);
  event(msg, 't2', 'text', 'start', '', 3);
  event(msg, 't2', 'text', 'chunk', 'last', 3);
  event(msg, 't2', 'text', 'end', 'last', 3);
  assert.equal(msg.actions.at(-1).content, 'last');
});

test('durable Chat shares ordered blocks, summaries and stable live identities', () => {
  const identities = new Map();
  const blocks = ['thinking','text','thinking','text'].map((type, order) => ({ id: `b${order}`, type, order, content: `part${order}`, thinking_summary: { text: `summary${order}`, revision: 1, generation: `b${order}` } }));
  const message = { message_id: 'r', role: 'assistant', content: 'part1part3', reasoning_content: 'part0part2', display_blocks: blocks };
  const projected = [{ id: 'live', actions: responseBlockActions(message).map(a => ({ ...a, streaming: true })) }];
  const live = toDisplayMessages([{ ...message, live: true }], projected, identities)[0];
  const saved = toDisplayMessages([message], [], identities)[0];
  assert.deepEqual(values(saved.actions.map(a => a.type)), ['thinking','text','thinking','text']);
  assert.deepEqual(values(saved.actions.map(a => a.id)), values(live.actions.map(a => a.id)));
  assert.equal(saved.actions[2].thinkingSummary, 'summary2');
});

test('MinimalBlocks creates separate summary rows around visible text', () => {
  const file = readFileSync('static/src/components/chat/MinimalBlocks.vue', 'utf8');
  const script = file.slice(file.indexOf('<script setup lang="ts">') + '<script setup lang="ts">'.length, file.indexOf('</script>'));
  const ast = ts.createSourceFile('component.ts', script, ts.ScriptTarget.Latest, true);
  const declaration = ast.statements.filter(ts.isVariableStatement).flatMap(s => [...s.declarationList.declarations]).find(d => d.name.getText(ast) === 'blockGroups');
  assert(declaration?.initializer);
  const code = ts.transpileModule(`exports.groups = ${declaration.initializer.getText(ast)}`, { compilerOptions: { target: ts.ScriptTarget.ES2022 } }).outputText;
  const msg = { actions: [] };
  for (const [order, [id, kind]] of [['r1','thinking'],['t1','text'],['r2','thinking']].entries()) {
    event(msg, id, kind, 'start', '', order);
    event(msg, id, kind, 'chunk', id, order);
  }
  const render = () => { const exports = {}; runInNewContext(code, { exports, props: { actions: msg.actions }, computed: fn => fn() }); return exports.groups; };
  const before = render();
  assert.deepEqual(values(before.map(g => g.type)), ['summary','text','summary']);
  applyResponseSummary([msg], { response_message_id:'r', block_id:'r2', generation:'r2', revision:1, summary:'second summary' });
  const after = render();
  assert.deepEqual(values(after.map(g => g.id)), values(before.map(g => g.id)));
  assert.equal(after[0].actions[0].thinkingSummary, undefined);
  assert.equal(after[2].actions[0].thinkingSummary, 'second summary');
});

test('real event handlers route blocks and late summaries without changing active text', () => {
  const exports = {};
  const code = ts.transpileModule(readFileSync('static/src/app/methods/taskPolling/aiStream.ts', 'utf8'), { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  const noop = () => {};
  const imports = {
    '@/utils/responseBlocks': load('static/src/utils/responseBlocks.ts'),
    '@/utils/markdownStreamDebug': load('static/src/utils/markdownStreamDebug.ts'),
    '../conversation/session': { currentConversationSession: () => null, ownsConversationSession: () => false },
    '../common': { debugLog: noop },
    '@/locales': { t: value => value }
  };
  runInNewContext(code, { exports, require: name => imports[name], setTimeout: () => 0 });
  const msg = { role:'assistant', actions: [], taskId:'task' };
  const host = { messages:[msg], currentMessageIndex:0, chatEnsureAssistantMessage:()=>msg,
    chatExpandBlock:noop, chatSetThinkingLock:noop, monitorShowThinking:noop, monitorShowSpeech:noop,
    scrollThinkingToBottom:noop, monitorEndModelOutput:noop, $forceUpdate:noop, conditionalScrollToBottom:noop };
  let index = 0;
  for (const [order, [id, kind]] of [['r1','Thinking'],['t1','Text'],['r2','Thinking'],['t2','Text']].entries()) {
    const data = { task_id:'task', response_message_id:'r', block_id:id, block_order:order, thinking_generation:id };
    exports.aiStreamMethods[`handle${kind}Start`].call(host, data, index++);
    exports.aiStreamMethods[`handle${kind}Chunk`].call(host, {...data, content:id}, index++);
    if (id !== 't2') exports.aiStreamMethods[`handle${kind}End`].call(host, {...data, full_content:id}, index++);
  }
  exports.aiStreamMethods.handleThinkingSummary.call(host, { response_message_id:'r', block_id:'r1', generation:'r1', revision:1, summary:'late summary' });
  assert.equal(msg.actions[0].thinkingSummary, 'late summary');
  assert.equal(msg.actions[2].thinkingSummary, undefined);
  assert.equal(msg.currentStreamingType, 'text');
  assert.deepEqual(values(msg.actions.map(a => a.content)), ['r1','t1','r2','t2']);
});
