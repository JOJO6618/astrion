const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ts = require('typescript');
const vue = require('vue');
const { parse, compileScript } = require('@vue/compiler-sfc');
const { deferred } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');
const tick = () => new Promise(resolve => setImmediate(resolve));
const snapshot = () => ({ name: 'Shared name', settings: { appearance: { material: 'plush', palette: 'apricot', blush: true, seams: true } } });

// Execute Vue's compiled setup and real reactivity. Templates/DOM/visuals are
// intentionally not simulated; lifecycle callbacks and timers are controlled here.
function component(file, props, imports, globals = {}) {
  const absolute = path.resolve(__dirname, '../../static/src/components/asta', file);
  const { descriptor } = parse(fs.readFileSync(absolute, 'utf8'));
  const compiled = compileScript(descriptor, { id: file });
  const code = ts.transpileModule(compiled.content, { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS } }).outputText;
  const module = { exports: {} }; const retired = []; const timers = [];
  vm.runInNewContext(code, {
    module, exports: module.exports, console, document: { hidden: false },
    setInterval: callback => { timers.push(callback); return callback; }, clearInterval: () => {},
    require: key => {
      if (key === 'vue') return { ...vue, onBeforeUnmount: callback => retired.push(callback) };
      if (imports[key]) return imports[key];
      if (key.endsWith('.vue')) return {};
      throw new Error(`Unmocked component dependency: ${key}`);
    }, ...globals
  }, { filename: absolute });
  const scope = vue.effectScope(); const events = [];
  const bindings = scope.run(() => module.exports.default.setup(props, { expose() {}, emit: (...args) => events.push(args) }));
  return { bindings, events, timers, unmount: () => { retired.forEach(callback => callback()); scope.stop(); } };
}
function editor(store, props = vue.reactive({ open: true })) {
  return { ...component('AstaAppearanceEditor.vue', props, {
    '@/stores/asta': { useAstaStore: () => store },
    '@/locales': { t: key => key }
  }), props };
}

test('appearance initializes synchronously from snapshot and preserves edits during refresh', async () => {
  const pending = deferred(); const store = { snapshot: snapshot(), load: () => pending.promise };
  const { bindings: b, unmount } = editor(store);
  assert.equal(b.ready.value, true); assert.equal(b.name.value, 'Shared name');
  b.name.value = 'Edited immediately'; store.snapshot = { ...snapshot(), name: 'Late snapshot' }; pending.resolve(true); await tick();
  assert.equal(b.name.value, 'Edited immediately'); unmount();
});

test('appearance load failure blocks save, retries, and retired load cannot overwrite reopening', async () => {
  let calls = 0; const pending = deferred();
  const store = { snapshot: null, error: 'offline', load: () => { calls++; return pending.promise; } };
  const { bindings: b, props, unmount } = editor(store);
  assert.equal(b.busy.value, true); assert.equal(b.ready.value, false);
  await b.save(); assert.equal(calls, 1);
  pending.resolve(false); await tick(); assert.equal(b.error.value, 'offline'); assert.equal(b.ready.value, false);
  const stale = deferred(); store.load = () => stale.promise; void b.initialize();
  props.open = false; await vue.nextTick(); store.snapshot = snapshot(); props.open = true; await vue.nextTick();
  b.name.value = 'reopened edit'; stale.resolve(true); await tick();
  assert.equal(b.name.value, 'reopened edit'); assert.equal(b.busy.value, false); unmount();
});

test('appearance save captures values and reopening resets busy after close', async () => {
  const pending = deferred(); const patches = [];
  const store = { snapshot: snapshot(), configure: patch => { patches.push(patch); return pending.promise; }, load: async () => true };
  const { bindings: b, props, events, unmount } = editor(store);
  b.name.value = '  New Asta name  '; b.appearance.value.palette = 'mint'; const save = b.save();
  b.appearance.value.palette = 'sky'; pending.resolve(true); await save;
  assert.equal(patches[0].name, 'New Asta name');
  assert.equal(patches[0].appearance.palette, 'mint'); assert.equal(events[0][0], 'close');
  props.open = false; await vue.nextTick(); props.open = true; await vue.nextTick();
  assert.equal(b.busy.value, false); assert.equal(b.ready.value, true); unmount();
});

test('schedule card recovers transient refresh error and ignores unmounted response', async () => {
  const calls = [];
  const c = component('AstaCard.vue', vue.reactive({ message: { id: 'card', card: { type: 'schedule' } } }), {
    '@/stores/asta': { useAstaStore: () => ({}), astaApi: () => { const p = deferred(); calls.push(p); return p.promise; } },
    '@/components/schedules/scheduleFormat': { describeSchedule: () => '', shortDate: () => '' },
    '@/locales': { t: key => key, currentLocale: { value: 'zh-CN' } },
    './cards.scss': {}
  });
  calls[0].reject(new Error('offline')); await tick(); assert.equal(c.bindings.error.value, 'offline');
  c.timers[0](); calls[1].resolve({ plan: { definition: { revision: 3 } } }); await tick();
  assert.equal(c.bindings.error.value, ''); assert.equal(c.bindings.definition.value.revision, 3);
  c.timers[0](); c.unmount(); calls[2].resolve({ plan: { definition: { revision: 4 } } }); await tick();
  assert.equal(c.bindings.definition.value.revision, 3);
});


test('composer ignores polling and running changes, measures only real drafts', async () => {
  const store = vue.reactive({ snapshot: { settings: { enabled: true }, running: false }, draft: { text: '', media: [], files: [] }, sending: false });
  const probe = { textContent: '', scrollHeight: 23 };
  const c = component('AstaComposer.vue', {}, {
    '@/stores/asta': { useAstaStore: () => store, astaApi: async () => ({}), uploadAstaMedia: async () => ({}) },
    '@/stores/computerUse': { useComputerStore: () => ({ available: false }) },
    '@/components/computer-use/useComputerApproval': { useComputerApproval: () => ({ application: vue.ref(null), collapsed: vue.ref(false) }) },
    '@/stores/ui': { useUiStore: () => ({}) },
    '@/stores/personalization': { usePersonalizationStore: () => ({ form: { send_shortcut: 'enter' } }) },
    '@/composables/useVoiceInput': { useVoiceInput: () => ({ active: false }) },
    '@/composables/speechBridge': { textareaTarget: () => null },
    '@/utils/sendShortcut': { resolveEnterIntent: () => 'send' },
    '@/locales': { t: key => key }
  }, { document: { createElement: () => probe, body: { append() {} } }, getComputedStyle: () => ({ font: '14px sans-serif', lineHeight: '24px' }) });
  c.bindings.editor.value = { style: {}, scrollHeight: 24, scrollTop: 0 };
  c.bindings.probe.value = probe;
  c.bindings.root.value = { clientWidth: 400 };
  store.snapshot = { settings: { enabled: true }, running: false };
  await vue.nextTick(); await vue.nextTick(); assert.equal(c.events.length, 0);
  store.draft.text = 'actual edit'; await tick(); assert.equal(c.events.length, 1);
  store.snapshot = { settings: { enabled: true }, running: true };
  await tick(); assert.equal(c.events.length, 1);
  store.draft.text = 'short\n'; await tick(); assert.equal(c.bindings.multiline.value, true);
  store.draft.text = 'short'; await tick(); assert.equal(c.bindings.multiline.value, false);
  c.unmount();
});
