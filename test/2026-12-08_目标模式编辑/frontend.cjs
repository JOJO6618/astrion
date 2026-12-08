const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const test = require('node:test');
const vue = require('vue');
const ts = require('typescript');
const { parse, compileScript } = require('@vue/compiler-sfc');
const { compile, deferred, noop, locale } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');
const plain = (value) => JSON.parse(JSON.stringify(value));

function fixture(fetch) {
  let session = { conversationId: 'conv_A', workspaceId: 'ws1', controller: new AbortController() };
  const requests = [], notices = [], toasts = [];
  const methods = compile('static/src/app/methods/taskPolling/goal.ts', {
    '@/locales': locale, '@/components/input/approvalModel': { updateReviewRecords: noop },
    '../message/ownership': { ensureMessageSession: () => session },
    '../conversation/session': { ownsConversationSession: (_host, owner) => owner === session },
  }, { fetch: async (url, options) => {
    requests.push({ url, options });
    return fetch ? fetch(url, options) : { ok: true, json: async () => ({ success: true,
      data: { conversation_id: 'conv_A', run_id: 'goal1', goal: 'new', status: 'running', revision: 6, goal_version: 1 },
      message: { message_id: 'notice', message: 'new', source: 'goal_update' },
    }) };
  } }).goalMethods;
  const host = { ...methods, currentConversationId: 'conv_A', currentHostWorkspaceId: 'ws1',
    goalProgress: { conversation_id: 'conv_A', run_id: 'goal1', goal: 'old', status: 'running', revision: 5, goal_version: 0, max_turns: 3 },
    goalDialogOpen: true, taskInProgress: true, streamingMessage: true,
    handleUserMessage: (notice) => notices.push(notice), uiPushToast: (toast) => toasts.push(toast),
  };
  return { host, requests, notices, toasts, navigate() { session = { ...session }; host.currentConversationId = 'conv_B'; } };
}

test('running edit sends identity/version without canceling or starting a task and displays the returned notice', async () => {
  const f = fixture();
  assert.equal(await f.host.handleUpdateGoal({ goal: 'new', max_turns: 7, goal_version: 0 }), true);
  assert.deepEqual(JSON.parse(f.requests[0].options.body), { action: 'update', run_id: 'goal1', goal: 'new', max_turns: 7, goal_version: 0 });
  assert.equal(f.host.taskInProgress, true);
  assert.equal(f.host.goalDialogOpen, false);
  assert.equal(f.notices.length, 1);
  assert.equal(f.host.goalSubmitting, false);
});

test('duplicate saves are blocked and failure keeps the editor open', async () => {
  const reply = deferred();
  const f = fixture(() => reply.promise);
  const pending = f.host.handleUpdateGoal({ goal: 'new' });
  assert.equal(f.host.goalSubmitting, true);
  assert.equal(await f.host.handleUpdateGoal({ goal: 'duplicate' }), false);
  reply.resolve({ ok: false, json: async () => ({ success: false, error: 'edit conflict' }) });
  assert.equal(await pending, false);
  assert.equal(f.requests.length, 1);
  assert.equal(f.host.goalDialogOpen, true);
  assert.equal(f.host.goalProgress.goal, 'old');
  assert.equal(f.toasts.length, 1);
  assert.equal(f.host.goalSubmitting, false);
});

test('late edit response cannot mutate another conversation or inject its notice', async () => {
  const reply = deferred();
  const f = fixture(() => reply.promise);
  const pending = f.host.handleUpdateGoal({ goal: 'new' });
  f.navigate();
  reply.resolve({ ok: true, json: async () => ({ success: true, data: { conversation_id: 'conv_A', revision: 9 }, message: { message_id: 'late' } }) });
  assert.equal(await pending, false);
  assert.equal(f.host.goalProgress.goal, 'old');
  assert.equal(f.host.goalDialogOpen, true);
  assert.equal(f.notices.length, 0);
});

test('continuation preserves the turn limit and explicitly clears an old token limit', async () => {
  const f = fixture();
  Object.assign(f.host, { taskInProgress: false, streamingMessage: false });
  Object.assign(f.host.goalProgress, { status: 'paused', max_tokens: 99 });
  let options;
  f.host.sendMessage = async (value) => { options = value; return true; };
  assert.equal(await f.host.handleContinueGoal(), true);
  assert.deepEqual(plain(options.goalOptions), { max_turns: 3, max_tokens: null });
});

function dialog() {
  const filename = 'static/src/components/overlay/GoalProgressDialog.vue';
  const { descriptor } = parse(fs.readFileSync(filename, 'utf8'), { filename });
  const script = compileScript(descriptor, { id: 'goal-edit-test' });
  const module = { exports: {} };
  vm.runInNewContext(ts.transpileModule(script.content, { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS } }).outputText, {
    module, exports: module.exports, require: (name) => {
      if (name === 'vue') return vue;
      if (name === '@/locales') return locale;
      if (name === '@/utils/goal') return { goalReason: noop, goalStatusLabel: noop };
      if (name.endsWith('.vue')) return { default: {} };
      throw new Error(`Unknown component import: ${name}`);
    },
  });
  const props = vue.reactive({ open: true, progress: { run_id: 'run1', goal: 'old', goal_version: 0, status: 'paused', max_turns: 3 }, taskBusy: false, submitting: false });
  const events = [];
  const scope = vue.effectScope();
  const state = scope.run(() => module.exports.default.setup(props, { expose: noop, emit: (...args) => events.push(args) }));
  return { props, state, events, close: () => scope.stop() };
}

test('dialog polling preserves draft and captured version, and emits an update while running', async () => {
  const f = dialog();
  try {
    f.state.target.value = 'draft';
    f.props.progress = { ...f.props.progress, goal: 'server edit', goal_version: 1, status: 'running', revision: 10 };
    await vue.nextTick();
    assert.equal(f.state.target.value, 'draft');
    f.state.submit();
    assert.deepEqual(plain(f.events), [['update', { goal: 'draft', max_turns: 3, goal_version: 0 }]]);
    f.props.open = false;
    await vue.nextTick();
    f.props.open = true;
    await vue.nextTick();
    assert.equal(f.state.target.value, 'server edit');
    assert.equal(f.state.original.value.goal_version, 1);
  } finally { f.close(); }
});

test('dialog validates turn limits, preserves paused state and switches a finished goal to a fresh draft', () => {
  const f = dialog();
  try {
    f.state.target.value = 'changed';
    f.state.maxTurns.value = 0;
    f.state.submit();
    assert.equal(f.events.length, 0);
    assert.equal(f.state.validation.value, 'goal.invalidLimit');
    f.state.maxTurns.value = 4;
    f.state.submit();
    assert.equal(f.events[0][0], 'update');
    assert.equal(f.props.progress.status, 'paused');
    f.props.progress.status = 'done';
    f.state.submit();
    assert.equal(f.events.length, 1);
    f.state.createGoal();
    assert.equal(f.state.target.value, '');
    assert.equal(f.state.turnsEnabled.value, false);
    f.state.target.value = 'fresh';
    f.state.submit();
    assert.deepEqual(plain(f.events[1]), ['start', { goal: 'fresh', max_turns: null }]);
  } finally { f.close(); }
});

test('persisted goal-update notice uses the real message handler without waking a paused UI', () => {
  const visibility = compile('static/src/utils/messageVisibility.ts');
  const shared = compile('static/src/app/methods/taskPolling/shared.ts', {
    '../../../utils/messageVisibility': visibility,
  });
  const methods = compile('static/src/app/methods/taskPolling/messaging.ts', {
    '../common': { debugLog: noop }, '../ui/shared': { parseSystemNoticeLabel: noop },
    '../conversation/display': { displayMessageTime: (value) => value }, './shared': shared,
  }).messagingMethods;
  const host = { ...methods, messages: [], taskInProgress: false, streamingMessage: false, stopRequested: true,
    moveTrailingEmptyAssistantPlaceholderAfterUserInsert: () => false,
    chatAddUserMessage(content, images, videos, media_refs, source, metadata) {
      const message = { role: 'user', content, metadata };
      this.messages.push(message);
      return message;
    }, $forceUpdate: noop, conditionalScrollToBottom: noop,
  };
  const metadata = { source: 'goal_update', message_source: 'goal_update', visibility: 'chat', starts_work: false, is_auto_generated: true };
  const event = { ...metadata, metadata, message_id: 'saved-edit', message: '【目标已修改】new' };
  host.handleUserMessage(event);
  host.handleUserMessage(event);
  assert.equal(host.messages.length, 1);
  assert.equal(host.messages[0].metadata.visibility, 'chat');
  assert.equal(host.messages[0].metadata.starts_work, false);
  assert.equal(host.taskInProgress, false);
  assert.equal(host.streamingMessage, false);
  assert.equal(host.stopRequested, true);
});
