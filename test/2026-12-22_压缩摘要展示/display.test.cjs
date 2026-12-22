const assert = require('node:assert/strict');
const test = require('node:test');
const fs = require('node:fs');
const vue = require('vue');
const ts = require('typescript');
const compiler = require('@vue/compiler-sfc');
const { compile, noop } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');
const rows = compile('static/src/components/chat/compressionDisplay.ts');
const { compressionMethods } = compile('static/src/app/methods/taskPolling/compression.ts', {
  '../common': { debugLog: noop }
});
const base = { conversation_id: 'conv', summary_id: 'summary', in_progress: true };
function fixture() {
  return { ...compressionMethods, currentConversationId: 'conv', snapshots: 0,
    refreshConversationSnapshot() { this.snapshots++; },
    uiPushToast() { assert.fail('unexpected toast'); } };
}

test('snapshot restores the current attempt, ignores foreign deltas and swaps one row for history', () => {
  const state = fixture();
  state.handleCompressionState({ ...base, stage: 'generating_summary', stream: {
    summary_id: 'summary', text: 'begin', retry: 2, max_retries: 9
  } }, true);
  const delta = data => state.handleCompressionUpdate('compression_delta', { ...base, ...data });
  delta({ text: 'x', summary_id: 'other' });
  delta({ text: 'x', conversation_id: 'other' });
  delta({ text: ' end' });
  assert.equal(state.compressionPreview.text, 'begin end');
  assert.equal(state.compressionPreview.enter, false);
  state.handleCompressionUpdate('compression_retry', { ...base, attempt: 3, max_attempts: 10 });
  assert.equal(state.compressionPreview.text, '');
  assert.equal(state.compressionPreview.retry_waiting, true);
  delta({ text: 'new answer' });
  assert.equal(state.compressionPreview.retry_waiting, false);
  assert.equal(state.compressionPreview.retry, 3);
  assert.equal(state.compressionPreview.max_retries, 9);
  state.handleCompressionFinished({ ...base, summary_text: 'new answer' });
  state.handleCompressionState({ conversation_id: 'conv', in_progress: false });
  assert.equal(state.snapshots, 1);
  assert.equal(state.compressionPreview.done, true);
  const history = [{ id: 'summary', role: 'user', metadata: { message_source: 'compression_handoff', summary_text: 'new answer' } }];
  assert.equal(rows.withCompressionRows(history, state.compressionPreview).length, 1);
  state.handleCompressionState({ conversation_id: 'conv', in_progress: false }, true);
  assert.equal(state.compressionPreview, null);
});

test('stop or exhausted retries discard the line and partial text, including late chunks', () => {
  for (const error of [undefined, 'provider failed']) {
    const state = fixture();
    state.handleCompressionState({ ...base, stage: 'waiting_for_tools' });
    state.handleCompressionState({ ...base, stage: 'generating_summary' });
    state.handleCompressionUpdate('compression_delta', { ...base, text: 'discard' });
    state.handleCompressionState({ ...base, in_progress: false, error });
    state.handleCompressionUpdate('compression_delta', { ...base, text: 'late' });
    assert.equal(rows.withCompressionRows([], state.compressionPreview).length, 0);
  }
});

test('Chat summary requires both its covered prefix and its visible branch anchor', () => {
  const path = ['input', 'answer', 'next'].map(message_id => ({ message_id, role: 'user' }));
  const archive = { id: 'summary', valid: true, content: 'saved', message_ids: ['input', 'answer'], after_message_id: 'next' };
  const messages = path.map(m => ({ messageId: m.message_id }));
  const projected = rows.withCompressionRows(messages, null, rows.chatArchiveRows(path, [archive]));
  assert.equal(projected[3].content, 'saved');
  assert.equal(messages.length, 3);
  for (const patch of [{ valid: false }, { after_message_id: 'different' }, { message_ids: ['other'] }]) {
    assert.equal(rows.chatArchiveRows(path, [{ ...archive, ...patch }]).size, 0);
  }
});

// Exercise the real SFC with Vue's host renderer. Simulate only layout metrics
// and Markdown output. No screenshots or dependency on a live model.
test('the Vue row follows while pinned, keeps the scroll position through handoff and can reopen', async () => {
  const filename = 'static/src/components/chat/CompressionSummary.vue';
  const { descriptor } = compiler.parse(fs.readFileSync(filename, 'utf8'), { filename });
  const script = compiler.compileScript(descriptor, { id: 'summary-test', inlineTemplate: true });
  const code = ts.transpileModule(script.content, { compilerOptions: {
    module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022
  } }).outputText;
  const mod = { exports: {} };
  let resize;
  class Observer { constructor(fn) { resize = fn; } observe() {} disconnect() {} }
  const markdown = { __esModule: true, default: { props: ['content', 'isStreaming'],
    setup: props => () => vue.h('markdown', { live: props.isStreaming }, props.content) } };
  const modules = { vue, './compressionDisplay': rows, './MarkdownRenderer.vue': markdown };
  new Function('require', 'exports', 'ResizeObserver', 'document', 'window', code)(
    key => modules[key], mod.exports, Observer, { hidden: false }, { matchMedia: () => ({ matches: true }) });
  const create = tag => ({ tag, props: {}, children: [], clientHeight: 100, scrollHeight: 400,
    get scrollTop() { return this.top || 0; }, set scrollTop(v) { this.top = Math.min(v, this.scrollHeight - this.clientHeight); } });
  const renderer = vue.createRenderer({
    createElement: create, createComment: create, createText: create,
    insert(el, parent, before) { el.parent = parent; parent.children.splice(before ? parent.children.indexOf(before) : parent.children.length, 0, el); },
    remove(el) { const items = el.parent.children; items.splice(items.indexOf(el), 1); },
    setElementText(el, text) { el.text = text; }, setText(el, text) { el.text = text; },
    parentNode: el => el.parent, nextSibling: el => el.parent.children[el.parent.children.indexOf(el) + 1],
    patchProp(el, key, old, value) { el.props[key] = value; }
  });
  const host = create('host');
  const walk = el => [el, ...el.children.flatMap(walk)];
  const find = key => walk(host).find(el => el.tag === key || el.props.class === key);
  const preview = vue.reactive({ summary_id: 'summary', text: 'partial', stage: 'generating_summary' });
  const row = vue.ref({ id: 'summary', preview });
  const readers = new Map();
  const app = renderer.createApp({ render: () => vue.h(mod.exports.default, { message: row.value, readers }) });
  app.config.globalProperties.$t = key => key;
  app.mount(host);
  const click = async () => { find('button').props.onClick({ stopPropagation: noop }); await vue.nextTick(); await vue.nextTick(); };
  assert.equal(find('reader'), undefined);
  await click();
  assert.equal(find('markdown').props.live, true);
  const reader = find('reader');
  assert.equal(reader.scrollTop, 300);
  preview.retry = 2; preview.max_retries = 9; preview.retry_waiting = true; preview.text = '';
  await vue.nextTick();
  assert.equal(find('attempt').text, '2/9');
  preview.retry_waiting = false; preview.text = 'second';
  await vue.nextTick();
  reader.scrollTop = 60; reader.props.onScroll();
  reader.scrollHeight = 700; resize();
  assert.equal(reader.scrollTop, 60);
  row.value = { id: 'summary', metadata: { summary_text: 'second' } };
  await vue.nextTick(); resize();
  assert.equal(find('reader'), reader);
  assert.equal(reader.scrollTop, 60);
  assert.equal(find('markdown').props.live, false);
  assert.equal(find('attempt'), undefined);
  await click(); await click();
  assert.equal(find('markdown').text, 'second');
  assert.equal(find('reader').scrollTop, 60);
  app.unmount();
});
