const assert = require('node:assert/strict');
const fs = require('node:fs');
const test = require('node:test');
const ts = require('typescript');
const { compile, pinia, noop } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');

const visibility = compile('static/src/utils/messageVisibility.ts');
const { mergeAssistantDisplayRuns } = compile('static/src/components/chat/assistantDisplayRuns.ts');
const computed = getter => ({ get value() { return getter(); } });
function calculations(file, names, bindings) {
  const source = fs.readFileSync(file, 'utf8').split('<script setup lang="ts">')[1].split('</script>')[0];
  const ast = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true);
  const nodes = ast.statements.filter(node => {
    if (ts.isFunctionDeclaration(node)) return names.includes(node.name?.text);
    return ts.isVariableStatement(node) && node.declarationList.declarations
      .some(decl => names.includes(decl.name.getText(ast)));
  });
  assert.equal(nodes.length, names.length);
  const code = ts.transpileModule(nodes.map(node => node.getText(ast)).join('\n') +
    `\nreturn {${names.join(',')}};`, { compilerOptions: { target: ts.ScriptTarget.ES2022 } }).outputText;
  return new Function(...Object.keys(bindings), code)(...Object.values(bindings));
}
function fixture(messages, chatMode = false) {
  const preference = { value: 'hide_all' };
  const props = { messages, chatMode };
  const api = calculations('static/src/components/chat/ChatArea.vue', [
    'isMultiAgentMessage', 'userHeaderSource', 'isHiddenUserMessage', 'isEmptyAssistantMessage',
    'filteredMessages', 'getFilteredMessagesSafe', 'isStackable', 'isEmptyTextAction', 'splitActionGroups'
  ], { props, computed, compactMessageDisplay: preference, ...visibility,
    ...compile('static/src/components/chat/compressionDisplay.ts'),
    mergeAssistantDisplayRuns, isActionVisible: () => true, userMDebug: noop });
  return { ...api, preference, props };
}
const user = (source, metadata = {}) => ({ role: 'user', metadata: { message_source: source, ...metadata } });
const assistant = id => ({ role: 'assistant', id, actions: [{ id, type: 'tool', tool: { name: id } }] });

test('hide-all keeps user input, guidance and compression rows, including legacy sources', () => {
  const visible = [user('user'), user('presend'), user('guidance', { visibility: 'compact' }),
    { role: 'user', content: 'legacy input' }, { role: 'user', source: 'guidance' },
    { role: 'user', metadata: { source: 'USER' } }, user('compression'), user('compression_handoff')];
  const hidden = ['sub_agent', 'multi_agent_notice',
    'background_command', 'goal', 'goal_review', 'workflow', 'notify', 'runtime_notice',
    'schedule', 'new_system_source'].map(source => user(source, { visibility: 'chat' }));
  hidden.push(user('sub_agent', { auto_message_type: 'multi_agent_output', visibility: 'chat' }),
    { role: 'user', auto_message_type: 'multi_agent_output' },
    user('user', { hidden: true }), user('guidance', { system_injected_image: true }));
  const f = fixture([...visible, ...hidden]);
  assert.deepEqual(Array.from(f.filteredMessages.value), visible);
});

test('hidden inline notices do not split minimal or stacked summaries', () => {
  for (const chatMode of [false, true]) {
    const messages = [user('user'), assistant('a'),
      user('goal_update', { starts_work: false }), assistant('b'),
      user('sub_agent', { auto_message_type: 'multi_agent_output', starts_work: false }), assistant('c'),
      user('workflow', { visibility: 'hidden', starts_work: false }), assistant('d')];
    const original = JSON.stringify(messages);
    const f = fixture(messages, chatMode);
    const result = f.filteredMessages.value;
    assert.equal(result.length, 2);
    assert.deepEqual(Array.from(result[1].actions, action => action.id), ['a', 'b', 'c', 'd']);
    assert.equal(result[1].displaySourceMessages.length, 4);
    assert.equal(f.splitActionGroups(result[1].actions).length, 1);
    const minimal = calculations('static/src/components/chat/MinimalBlocks.vue', ['blockGroups'], {
      computed, props: { actions: result[1].actions }
    });
    assert.equal(minimal.blockGroups.value.length, 1);
    assert.equal(minimal.blockGroups.value[0].type, 'summary');
    assert.equal(JSON.stringify(messages), original);
  }
});

test('user input and guidance retain boundaries, assistant body text retains its place', () => {
  for (const boundary of [user('user'), user('presend'), user('guidance')]) {
    const f = fixture([assistant('a'), user('goal_review'), boundary, assistant('b')]);
    assert.equal(f.filteredMessages.value.length, 3);
    assert.strictEqual(f.filteredMessages.value[1], boundary);
  }
  const first = assistant('a');
  first.actions.push({ id: 'text', type: 'text', content: 'answer' });
  const f = fixture([first, user('goal_review', { starts_work: true }), assistant('b')]);
  assert.equal(f.filteredMessages.value.length, 2);
  assert.deepEqual(Array.from(f.splitActionGroups(f.filteredMessages.value[0].actions), group => group.kind),
    ['stack', 'single']);
  assert.equal(f.filteredMessages.value[1].id, 'b');
});

test('switching back restores legacy visibility and work boundaries', () => {
  const team = user('sub_agent', { auto_message_type: 'multi_agent_output', visibility: 'chat' });
  const f = fixture([assistant('a'), user('goal_review', { starts_work: true }), assistant('b'), team, assistant('c')]);
  assert.equal(f.filteredMessages.value.length, 2);
  f.preference.value = 'hidden';
  assert.equal(f.filteredMessages.value.length, 4);
  assert.ok(f.filteredMessages.value.includes(team));
  for (const mode of ['full', 'brief']) {
    f.preference.value = mode;
    assert.equal(f.filteredMessages.value.length, 5);
  }
  f.preference.value = 'hide_all';
  assert.equal(f.filteredMessages.value.length, 2);
});

function settingsFixture(cache) {
  const storage = new Map(cache ? [['agents_personalization_experiments', JSON.stringify(cache)]] : []);
  const { usePersonalizationStore } = compile('static/src/stores/personalization.ts', {
    pinia, '@/utils/browserLocation': {}, '@/locales': { t: key => key, currentLocale: { value: 'zh-CN' } },
    './model': { useModelStore: () => ({ setHiddenModels: noop }) },
    '@/utils/theme': { applyThemeKey: noop }, '@/utils/saveQueue': {},
    '@/utils/conversationFontSize': {
      conversationFontSize: { value: 15 }, hydrateConversationFontSize: noop,
      readConversationFontSizeCache: () => null,
      conversationFontFamily: { value: 'serif' }, hydrateConversationFontFamily: noop,
      readConversationFontFamilyCache: () => null
    },
    '@/utils/sendShortcut': { DEFAULT_SEND_SHORTCUT: 'mod_enter', normalizeSendShortcut: () => 'mod_enter' }
  }, { window: { localStorage: { getItem: key => storage.get(key) ?? null,
    setItem: (key, value) => storage.set(key, value) } } });
  const store = usePersonalizationStore();
  const saved = [];
  store.scheduleAutoSave = key => saved.push([key, store.form[key]]);
  store.flushAutoSave = noop;
  return { store, saved, storage };
}

test('settings default to hide-all and round-trip all four choices through load and cache', () => {
  const { store, saved, storage } = settingsFixture();
  assert.equal(store.form.compact_message_display, 'hide_all');
  assert.equal(store.experiments.compactMessageDisplay, 'hide_all');
  for (const mode of ['full', 'brief', 'hidden', 'hide_all']) {
    store.setCompactMessageDisplay(mode);
    assert.equal(store.form.compact_message_display, mode);
    assert.equal(saved.at(-1)[1], mode);
    const cache = JSON.parse(storage.get('agents_personalization_experiments'));
    const reloaded = settingsFixture(cache).store;
    assert.equal(reloaded.experiments.compactMessageDisplay, mode);
    reloaded.applyPersonalizationData({ compact_message_display: mode });
    assert.equal(reloaded.form.compact_message_display, mode);
    assert.equal(reloaded.experiments.compactMessageDisplay, mode);
  }
  // Stale local preferences must not override the new server default.
  const stale = settingsFixture({ compactMessageDisplay: 'brief' }).store;
  stale.applyPersonalizationData({});
  assert.equal(stale.form.compact_message_display, 'hide_all');
});
