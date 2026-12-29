const assert = require('node:assert/strict');
const test = require('node:test');
const fs = require('node:fs');
const ts = require('typescript');
const vue = require('vue');
const compiler = require('@vue/compiler-sfc');
const { renderToString } = require('@vue/server-renderer');
const { compile, noop, locale } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');
const visibility = compile('static/src/utils/messageVisibility.ts');
const display = compile('static/src/components/chat/assistantDisplayRuns.ts');
const filename = 'static/src/components/chat/ChatArea.vue';
const component = compiler.parse(fs.readFileSync(filename, 'utf8'), { filename }).descriptor;
const ast = ts.createSourceFile(filename, component.scriptSetup.content, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
const names = ['RENDERABLE_ACTION_TYPES', 'isActionVisible', 'isMultiAgentMessage', 'userHeaderSource',
  'isHiddenUserMessage', 'isEmptyAssistantMessage', 'filteredMessages', 'getFilteredMessagesSafe',
  'assistantRounds', 'assistantFooters', 'extractAssistantPlainText', 'assistantWorkLabel',
  'formatDurationMs', 'shouldShowAssistantHeader'];
const nodes = ast.statements.filter(node => ts.isFunctionDeclaration(node) ? names.includes(node.name?.text) :
  ts.isVariableStatement(node) && node.declarationList.declarations.some(d => names.includes(d.name.getText(ast))));
assert.equal(nodes.length, names.length);
const code = ts.transpile(nodes.map(n => n.getText(ast)).join('\n') + `\nreturn {${names.join(',')}};`,
  { target: ts.ScriptTarget.ES2022 });
const start = '2026-12-22T12:00:00Z';
const working = { status: 'working', started_at: start };
const done = { ...working, status: 'completed', duration_ms: 83000 };
const user = (id, source, timer) => ({ role: 'user', message_id: id, metadata: {
  message_source: source, starts_work: !!timer, work_timer: timer,
  ...(source === 'multi_agent_notice' ? { auto_message_type: 'multi_agent_output', visibility: 'chat' } : {})
} });
const answer = id => ({ role: 'assistant', id, actions: [{ id, type: 'text', content: id }] });
function fixture(messages, mode) {
  const bindings = { ...visibility, ...display, props: { messages }, compactMessageDisplay: vue.ref(mode),
    nowMs: vue.ref(Date.parse(start) + 5000), currentLocale: vue.ref('zh-CN'), userMDebug: noop,
    computed: vue.computed, t: (_, {duration}) => duration };
  return new Function(...Object.keys(bindings), code)(...Object.values(bindings));
}
const { syncMethods } = compile('static/src/app/methods/taskPolling/sync.ts', {
  '@/utils/browserLocation': {}, '../common': {}, '../../../stores/resource': {}, '../auxiliaryOwnership': {}
});
for (const mode of ['full', 'brief', 'hidden', 'hide_all']) {
  for (const source of ['multi_agent_notice', 'background_command', 'goal_review', 'guidance']) {
    test(`${mode} preserves both headers and completed footer for ${source}`, () => {
      const first = user('a', 'user', done);
      first.metadata.token_speed = { avg_tps: 23 };
      const batch = source === 'guidance' ? ['g1', 'g2'].map(id => {
        const lead = user(id, source);
        lead.metadata.guidance_lead_in = true;
        return lead;
      }) : [];
      const messages = vue.reactive([first, answer('A'), ...batch, user('b', source, working), answer('B')]);
      const ui = fixture(messages, mode);
      const index = ui.filteredMessages.value.findIndex(m => m.id === 'B');
      if (source === 'guidance') {
        const ids = Array.from(ui.filteredMessages.value.slice(2, index), m => m.message_id);
        assert.deepEqual(ids, ['g1', 'g2', 'b']);
        assert.equal(ui.assistantRounds.value.rounds.length, 2);
      }
      assert.ok(index > 1);
      assert.equal(ui.shouldShowAssistantHeader(1), true);
      assert.equal(ui.assistantWorkLabel(1), '');
      assert.equal(ui.assistantFooters.value.get(1).duration, '01:23');
      assert.equal(ui.assistantFooters.value.get(1).speed.avg_tps, 23);
      assert.equal(ui.extractAssistantPlainText(ui.filteredMessages.value[1]), 'A');
      assert.equal(ui.shouldShowAssistantHeader(index), true);
      assert.equal(ui.assistantWorkLabel(index), '00:05');
      assert.equal(ui.assistantFooters.value.has(index), false);
      const host = { ...syncMethods, messages, currentConversationId: 'c' };
      const event = { message_id: 'b', conversation_id: 'c', work_timer: { ...done, duration_ms: 5000 } };
      host.handleWorkTimerCompleted({ ...event, conversation_id: 'other' });
      assert.equal(ui.assistantWorkLabel(index), '00:05');
      host.handleWorkTimerCompleted(event);
      assert.equal(ui.assistantWorkLabel(index), '');
      assert.equal(ui.assistantFooters.value.get(index).duration, '00:05');
      assert.equal(ui.assistantFooters.value.get(index).copyable, true);
      assert.equal(ui.assistantFooters.value.get(index).speed, undefined);
      assert.equal(ui.assistantFooters.value.get(1).duration, '01:23');
    });
  }
}

test('inline notices and compression keep one running timer', () => {
  const ui = fixture([user('a', 'user', working), answer('A'), user('c', 'compression_handoff'),
    user('n', 'background_command'), answer('B')], 'full');
  assert.equal(ui.assistantRounds.value.headers.size, 1);
  assert.equal(ui.assistantWorkLabel(1), '00:05');
  assert.equal(ui.assistantFooters.value.size, 0);
});

test('task terminal states settle the reply even with background activity', () => {
  const context = { '../common': { debugLog: noop, goalModeDebugLog: noop }, '@/locales': locale,
    '../../../stores/task': { useTaskStore: () => ({ currentTaskId: 't', clearTask: noop }) },
    '../conversation/session': { currentConversationSession: noop },
    './shared': compile('static/src/app/methods/taskPolling/shared.ts', { '../../../utils/messageVisibility': visibility }) };
  const handlers = Object.assign({}, ...['completion', 'placeholder', 'compression'].map(
    name => compile(`static/src/app/methods/taskPolling/${name}.ts`, context)[name + 'Methods']));
  for (const kind of ['handleTaskComplete', 'handleTaskStopped', 'handleTaskError']) {
    for (const flag of ['has_running_multi_agent', 'has_running_background_commands']) {
      const h = { ...handlers, messages: [user('a', 'user', { ...working }), answer('A')],
        startMultiAgentTaskProbe: noop, startWaitingTaskProbe: noop, stopWaitingTaskProbe: noop,
        scheduleTodoListRefresh: noop, scheduleGeneratedTitleRefresh: noop, uiPushToast: noop, $forceUpdate: noop };
      h[kind]({ [flag]: true, message: 'network error' });
      assert.equal(h.messages[0].metadata.work_timer.status, 'completed');
    }
  }
});

test('Vue renders the actual copy, speed and duration slots in order', async () => {
  const template = component.template.content;
  const part = template.slice(template.indexOf('<MessageActions'), template.indexOf('</MessageActions>') + '</MessageActions>'.length);
  const actions = compiler.parse(fs.readFileSync('static/src/components/chat/MessageActions.vue','utf8')).descriptor;
  const app = vue.createSSRApp({ template: part, data: () => ({ index: 1, msg: {}, ICONS: {},
    assistantFooters: new Map([[1, { speed: 23, copyable: true, duration: '01:23' }]]) }),
    methods: { formatTokenSpeed: n => String(n), isTokenSpeedCopied: () => false, copyAssistantPlainText: noop } });
  app.config.globalProperties.$t = (key, args) => key === 'chat.tokenSpeedValue' ? `${args.value} tokens/s` : key;
  app.component('MessageActions', { props: ['tokenSpeed'], template: actions.template.content });
  app.component('MessageActionButton', { template: '<button>copy</button>' });
  const html = await renderToString(app);
  assert.match(html, /copy<\/button>[\s\S]*23 tokens\/s[\s\S]*01:23/);
});

test('tool-only tails cannot move the previous copy button or include a notification', () => {
  const tool = id => ({ role: 'assistant', id, actions: [{ type: 'tool', tool: { name: 'read_file' } }] });
  const ui = fixture([user('a', 'user', done), answer('A'), user('n', 'background_command'), tool('a-end'),
    user('b', 'multi_agent_notice', done), tool('b-end')], 'full');
  assert.equal(ui.assistantFooters.value.get(1).copyable, true);
  assert.equal(ui.assistantFooters.value.has(3), false);
  assert.equal(ui.assistantFooters.value.get(5).copyable, false);
  assert.equal(ui.assistantFooters.value.get(5).duration, '01:23');
});

test('goal continuation immediately creates a timed waiting header', () => {
  const { pinia } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');
  const chat = compile('static/src/stores/chat.ts', { pinia, '@/utils/messageVisibility': visibility }).useChatStore();
  chat.messages.push(user('a', 'user', done), answer('A'));
  const imports = { '../common': { debugLog: noop }, '../ui/shared': {},
    '../conversation/display': compile('static/src/app/methods/conversation/display.ts'),
    './shared': compile('static/src/app/methods/taskPolling/shared.ts', { '../../../utils/messageVisibility': visibility }) };
  const host = { ...compile('static/src/app/methods/taskPolling/placeholder.ts', imports).placeholderMethods,
    ...compile('static/src/app/methods/taskPolling/messaging.ts', imports).messagingMethods,
    messages: chat.messages, chatAddUserMessage: chat.addUserMessage, $forceUpdate: noop, conditionalScrollToBottom: noop,
    chatStartAssistantMessage() { chat.startAssistantMessage(); this.currentMessageIndex = chat.currentMessageIndex; } };
  host.handleUserMessage({ task_id: 't', message_id: 'next', message: 'continue', metadata: {
    source: 'goal_review', message_source: 'goal_review', starts_work: true, visibility: 'compact', work_timer: working } });
  assert.equal(chat.messages.at(-1).awaitingFirstContent, true);
  const ui = fixture(chat.messages, 'hide_all');
  assert.equal(ui.assistantWorkLabel(2), '00:05');
  assert.equal(ui.assistantFooters.value.get(1).duration, '01:23');
});
