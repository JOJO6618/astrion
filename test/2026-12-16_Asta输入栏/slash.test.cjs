const assert = require('node:assert/strict');
const test = require('node:test');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ts = require('typescript');
const { parse, compileScript } = require('@vue/compiler-sfc');
const vue = require('vue');
const pinia = require('pinia');
const { compile, deferred, locale } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');
const tokens = compile('static/src/components/input/slashToken.ts');
const tick = () => new Promise((resolve) => setImmediate(resolve));
const menuFile = path.resolve(__dirname, '../../static/src/components/asta/AstaSlashMenu.vue');
const script = compileScript(parse(fs.readFileSync(menuFile, 'utf8')).descriptor, { id: 'menu' });
const code = ts.transpileModule(script.content, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS }
}).outputText;

function fixture(t) {
  const calls = [],
    events = [],
    storage = new Map(),
    timers = new Set();
  const lib = compile(
    'static/src/stores/asta.ts',
    { pinia, '@/locales': locale },
    {
      Headers,
      window: {},
      crypto: require('node:crypto').webcrypto,
      localStorage: {
        getItem: (key) => storage.get(key),
        setItem: (key, value) => storage.set(key, value)
      },
      fetch: (url, options) => {
        const wait = deferred();
        calls.push({ url, options, ...wait });
        return wait.promise;
      }
    }
  );
  pinia.setActivePinia(pinia.createPinia());
  const store = lib.useAstaStore();
  store.snapshot = {
    conversation_id: 'conv_asta_a',
    settings: { enabled: true },
    context_tokens: 300
  };
  const editor = {
    value: '',
    selectionStart: 0,
    selectionEnd: 0,
    setRangeText(value, a, b) {
      this.value = this.value.slice(0, a) + value + this.value.slice(b);
      this.selectionStart = this.selectionEnd = a + value.length;
    }
  };
  const mod = { exports: {} };
  const imports = {
    vue: { ...vue, onBeforeUnmount: (cb) => t.after(cb) },
    '@/stores/asta': lib,
    '@/locales': locale,
    '@/components/input/slashToken': tokens,
    '@/components/input/SlashMenuList.vue': {},
    '@/stores/personalization': { usePersonalizationStore: () => ({}) },
    '@/stores/ui': { useUiStore: () => ({ pushToast: (v) => events.push(['toast', v]) }) },
    '@/stores/nativeBrowser': {
      useNativeBrowserStore: () => ({}),
      nativeBrowserAvailable: () => false
    }
  };
  vm.runInNewContext(code, {
    module: mod,
    exports: mod.exports,
    require: (key) => imports[key],
    AbortController,
    setTimeout: (cb) => {
      timers.add(cb);
      return cb;
    },
    clearTimeout: (cb) => timers.delete(cb)
  });
  const scope = vue.effectScope();
  t.after(() => scope.stop());
  const menu = scope.run(() =>
    mod.exports.default.setup({ editor }, { expose() {}, emit: (...args) => events.push(args) })
  );
  function type(text, pos = text.length) {
    store.draft.text = editor.value = text;
    editor.selectionStart = editor.selectionEnd = pos;
    menu.refresh();
  }
  const key = (key, extra = {}) =>
    menu.keydown({ key, preventDefault() {}, stopPropagation() {}, ...extra });
  const reply = (call, body) =>
    call.resolve({ ok: true, json: async () => ({ success: true, ...body }) });
  return { store, lib, menu, type, key, reply, calls, events, timers };
}

test('shared parser respects line offsets, paths, ordinary slashes and double slash', () => {
  assert.equal(tokens.slashToken('https://example.org'), null);
  assert.equal(tokens.slashToken('src/path'), null);
  assert.equal(tokens.slashToken('hello //abc', 45).start, 40);
  assert.equal(tokens.slashToken('hello //abc', 45).doubleSlash, true);
  assert.equal(tokens.slashToken('a\n/任务').query, '任务');
});

test('workspace selection preserves surrounding text, survives reload and retry, clears after ACK', async (t) => {
  const { store, lib, menu, type, key, reply, calls } = fixture(t);
  type('/');
  assert.ok(!menu.items.value.some((row) => row.id === 'model'));
  assert.equal(key('Enter', { isComposing: true }), false);
  type('before /dispatch after', 16);
  key('Enter');
  await tick();
  assert.equal(calls[0].url, '/api/asta/workspaces');
  reply(calls[0], {
    workspaces: [
      { id: 'a', name: 'One', path: '/one' },
      { id: 'b', name: 'Two', path: '/two' }
    ]
  });
  await tick();
  key('ArrowDown');
  key('Enter');
  assert.equal(store.draft.text, 'before  after');
  assert.equal(store.draft.dispatch.id, 'b');
  const restored = lib.useAstaStore(pinia.createPinia());
  assert.equal(restored.draft.dispatch.id, 'b');
  const first = store.send();
  await tick();
  const body = JSON.parse(calls[1].options.body);
  assert.equal(body.dispatch_workspace_id, 'b');
  assert.equal(body.message, 'before  after');
  calls[1].reject(new Error('offline'));
  await first;
  assert.equal(store.draft.dispatch.id, 'b');
  const second = store.send();
  await tick();
  assert.deepEqual(JSON.parse(calls[2].options.body), body);
  reply(calls[2], {
    message: {
      id: body.message_id,
      status: 'accepted',
      role: 'user',
      text: body.message,
      sequence: 1
    }
  });
  await second;
  assert.equal(store.draft.dispatch, null);
  assert.equal(store.draft.text, '');
});

test('double slash selects an Asta skill and Escape returns to the parent without sending', async (t) => {
  const { store, menu, type, key, reply, calls } = fixture(t);
  type('//pdf');
  await tick();
  assert.equal(calls[0].url, '/api/asta/skills');
  const skill = { name: 'pdf', description: 'Document', path: '.astrion/skills/pdf/SKILL.md' };
  reply(calls[0], { skills: [skill] });
  await tick();
  key('Enter');
  assert.equal(store.draft.skills[0].path, skill.path);
  assert.equal(store.draft.text, '');
  type('//');
  await tick();
  key('Escape');
  await tick();
  assert.equal(menu.mode.value, 'root');
  assert.ok(calls[1].options.signal.aborted);
  key('Escape');
  assert.equal(menu.token.value, null);
  assert.equal(calls.length, 2);
});

test('task query lives only in the open submenu and navigates with both identities', async (t) => {
  const { type, key, reply, calls, events, timers, menu } = fixture(t);
  type('/tasks');
  key('Enter');
  await tick();
  assert.equal(calls[0].url, '/api/asta/tasks');
  reply(calls[0], {
    conversation_id: 'conv_asta_a',
    tasks: [
      {
        id: 't',
        workspace: 'One',
        workspace_id: 'one',
        conversation_id: 'conv_abc',
        title: 'Fix',
        created_at: 1,
        status: 'question'
      }
    ]
  });
  await tick();
  assert.equal(timers.size, 1);
  assert.equal(menu.items.value[0].label, 'Fix');
  key('Enter');
  await tick();
  assert.equal(timers.size, 0);
  assert.equal(events[0][0], 'navigate');
  assert.equal(events[0][1].workspaceId, 'one');
  assert.equal(events[0][1].conversationId, 'conv_abc');
});

test('commands open the corresponding UI and manual compression posts only to Asta', async (t) => {
  const { type, key, calls, events, store } = fixture(t);
  for (const command of ['image', 'video', 'upload', 'clear', 'appearance', 'context']) {
    type('/' + command);
    key('Enter');
  }
  assert.deepEqual(
    events.map((row) => row[1]),
    ['images', 'videos', 'files', 'clear', 'appearance', 'context']
  );
  type('/compress');
  key('Enter');
  await tick();
  assert.equal(calls.length, 1);
  assert.equal(calls[0].url, '/api/asta/compress');
  assert.deepEqual(JSON.parse(calls[0].options.body), {
    conversation_id: store.snapshot.conversation_id
  });
});
