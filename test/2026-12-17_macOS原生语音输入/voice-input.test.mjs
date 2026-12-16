import { test } from 'node:test';
import assert from 'node:assert/strict';
import { build } from 'esbuild';

const result = await build({
  stdin: { resolveDir: process.cwd(), contents: `
    export { createRenderer, nextTick, ref } from 'vue';
    export { useVoiceInput } from './static/src/composables/useVoiceInput';
    export { textareaTarget } from './static/src/composables/speechBridge';
    export { richTextTarget } from './static/src/components/input/voice/richTextTarget';
    export { setViewVisible } from '@/app/methods/ui/viewVisibility';` },
  platform: 'node', format: 'esm', bundle: true, write: false,
  plugins: [{ name: 'i18n', setup(builder) {
    builder.onResolve({ filter: /^@\/locales$/ }, () => ({ namespace: 'mock', path: 'locales' }));
    builder.onLoad({ filter: /.*/, namespace: 'mock' }, () => ({ contents: 'export const t = key => key' }));
  } }]
});
globalThis.window = {};
const { createRenderer, nextTick, ref, useVoiceInput, textareaTarget, richTextTarget, setViewVisible } =
  await import('data:text/javascript;base64,' + Buffer.from(result.outputFiles[0].text).toString('base64'));

async function fixture(t, shortcut = 'Fn', desktop = true) {
  const calls = [], warnings = [], writes = [];
  let receive, hold, tick, now = 0, modal = false, voice;
  const owner = ref('one'), blocked = ref(false);
  const input = { value: 'abXYZcd', selectionStart: 2, selectionEnd: 5, isConnected: true,
    focus() {}, getClientRects: () => [1], contains: target => target === input,
    setSelectionRange(a, b) { this.selectionStart = a; this.selectionEnd = b; } };
  const bridge = {
    listen(fn) { receive = fn; return () => { receive = null; }; },
    async request(type, id) {
      if (type === 'preferences') return { preferences: { enabled: true, shortcut } };
      calls.push({ type, id }); return {};
    }
  };
  globalThis.window = Object.assign(new EventTarget(), {
    astrionSpeech: desktop ? bridge : undefined,
    setTimeout(fn, ms) { assert.equal(ms, 350); hold = fn; return 1; },
    clearTimeout() { hold = undefined; },
    setInterval(fn) { tick = fn; return 2; }, clearInterval() { tick = undefined; }
  });
  globalThis.document = { activeElement: input, hasFocus: () => true, querySelector: () => modal };
  t.mock.method(performance, 'now', () => now);
  const noop = () => {};
  const renderer = createRenderer({ insert: noop, remove: noop, createComment: () => ({}), parentNode: () => null, nextSibling: () => null });
  const app = renderer.createApp({ setup() {
    voice = useVoiceInput({ identity: () => owner.value, blocked: () => blocked.value, editor: () => input,
      capture: () => textareaTarget(input, () => input.value, value => { writes.push(value); input.value = value; }),
      notify: message => warnings.push(message) });
    return () => null;
  } });
  app.mount({}); await nextTick();
  t.after(() => { app.unmount(); setViewVisible(true); delete globalThis.window; delete globalThis.document; });
  return { voice, calls, warnings, writes, input, owner, blocked,
    event(type, extra = {}) { receive({ type, id: calls.at(-1)?.id, ...extra }); },
    key(key, extra = {}, kind = 'keydown') {
      const e = Object.assign(new Event(kind, { cancelable: true }), { key, code: key, ...extra });
      window.dispatchEvent(e); return e.defaultPrevented;
    },
    modal(value) { modal = value; }, hold() { hold?.(); }, advance(ms) { now += ms; tick?.(); }
  };
}

test('only the final transcript replaces a selection, Enter never forwards to send', async t => {
  const f = await fixture(t);
  let sends = 0;
  window.addEventListener('keydown', () => sends++);
  f.voice.start(); f.event('listening');
  f.event('partial', { text: 'A' }); f.event('partial', { text: 'AB' });
  assert.deepEqual([f.voice.before, f.voice.live, f.voice.after], ['ab', 'AB', 'cd']);
  assert.deepEqual(f.writes, []);
  assert.ok(f.key('Enter'));
  assert.equal(f.voice.phase, 'finishing');
  f.event('final', { text: 'ABC' }); await nextTick();
  assert.ok(f.key('Enter', { repeat: true }));
  assert.equal(sends, 0);
  assert.deepEqual(f.writes, ['abABCcd']);
  assert.deepEqual([f.input.selectionStart, f.input.selectionEnd], [5, 5]);
  assert.deepEqual(f.calls.map(c => c.type), ['start', 'stop']);
});

test('Escape cancels without hiding Quick Chat and restores the original selection', async t => {
  const f = await fixture(t);
  f.voice.start(); f.event('listening'); f.event('partial', { text: 'ignored' });
  f.input.setSelectionRange(0, 0);
  assert.ok(f.key('Escape')); await nextTick();
  assert.equal(f.calls[1].type, 'cancel');
  assert.deepEqual([f.input.value, f.input.selectionStart, f.input.selectionEnd], ['abXYZcd', 2, 5]);
  assert.equal(f.voice.active, false);
});

test('identity, visibility, disabled state and concurrent edits guard the draft', async t => {
  const f = await fixture(t);
  f.voice.start(); const old = f.calls[0].id; f.owner.value = 'two';
  f.voice.start(); f.event('final', { id: old, text: 'stale' }); assert.ok(f.voice.active);
  setViewVisible(false); assert.ok(!f.voice.active); setViewVisible(true);
  f.voice.start(); f.blocked.value = true; f.voice.start(); assert.ok(!f.voice.active);
  f.blocked.value = false; f.voice.start(); f.input.value = 'changed'; f.event('final', { text: 'overwrite' });
  assert.deepEqual(f.writes, []);
  assert.equal(f.calls.filter(c => c.type === 'cancel').length, 3);
});

test('Fn ignores short taps, modal dialogs and IME, release confirms', async t => {
  const f = await fixture(t);
  f.event('fn-down'); f.event('fn-up'); f.hold();
  f.modal(true); f.event('fn-down'); f.hold(); f.event('fn-up'); f.modal(false);
  window.dispatchEvent(new Event('compositionstart')); f.event('fn-down'); f.hold(); f.event('fn-up');
  window.dispatchEvent(new Event('compositionend')); assert.deepEqual(f.calls, []);
  f.event('fn-down'); f.hold(); f.event('listening'); f.event('fn-up');
  assert.deepEqual(f.calls.map(c => c.type), ['start', 'stop']);
});

test('custom chord ends on modifier release and a late permission callback is discarded', async t => {
  const f = await fixture(t, 'Ctrl+KeyB');
  assert.ok(f.key('b', { code: 'KeyB', ctrlKey: true })); f.hold();
  f.key('Control', { code: 'ControlLeft' }, 'keyup'); f.event('listening');
  assert.deepEqual(f.calls.map(c => c.type), ['start', 'cancel']); assert.equal(f.voice.active, false);
});

test('one minute ends once and never restarts', async t => {
  const f = await fixture(t);
  f.voice.start(); f.event('listening'); f.advance(59000); assert.equal(f.voice.time, '00:59');
  f.advance(1000); f.advance(1500); assert.equal(f.voice.time, '01:00');
  f.event('final', { text: 'done' }); assert.equal(f.voice.active, false);
  assert.deepEqual(f.calls.map(c => c.type), ['start', 'stop']);
});

test('without the macOS preload there is no entry or shortcut', async t => {
  const f = await fixture(t, 'Fn', false);
  f.voice.start(); assert.equal(f.voice.enabled, false); assert.equal(f.key('Enter'), false);
  assert.deepEqual(f.calls, []);
});

// Real ProseMirror selections and transactions, including non-text nodes.
test('Agent and Chat keep file and skill references on either side of dictation', async () => {
  const { Schema } = await import('@tiptap/pm/model');
  const { EditorState, TextSelection } = await import('@tiptap/pm/state');
  const schema = new Schema({ nodes: {
    doc: { content: 'paragraph+' }, paragraph: { content: 'inline*' }, text: { group: 'inline' },
    mention: { group: 'inline', inline: true, atom: true, attrs: { id: {}, label: {} } }
  } });
  const file = schema.node('mention', { id: 'file://readme.md', label: 'readme.md' });
  const skill = schema.node('mention', { id: 'skill', label: 'review' });
  const doc = schema.node('doc', null, [schema.node('paragraph', null, [file, schema.text('XYZ'), skill])]);
  const transactions = [];
  const instance = { isEditable: true, isDestroyed: false,
    state: EditorState.create({ doc, selection: TextSelection.create(doc, 2, 5) }),
    view: { dispatch(tr) { transactions.push(tr); instance.state = instance.state.apply(tr); } } };
  const capture = () => richTextTarget(instance, () => {});
  const target = capture();
  assert.deepEqual([target.before, target.after], ['readme.md', 'review']);
  const stale = capture();
  instance.state = instance.state.apply(instance.state.tr.setSelection(TextSelection.create(doc, 1)));
  target.apply('speech');
  assert.equal(transactions.length, 1);
  const paragraph = instance.state.doc.firstChild;
  assert.equal(paragraph.textContent, 'speech');
  assert.ok(paragraph.firstChild.eq(file) && paragraph.lastChild.eq(skill));
  assert.equal(instance.state.selection.from, 8);
  stale.apply('obsolete');
  assert.equal(transactions.length, 1);
});
