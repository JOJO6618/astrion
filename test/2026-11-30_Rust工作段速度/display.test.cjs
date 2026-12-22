const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const ts = require('typescript');
const { compile } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');

const { syncMethods } = compile('static/src/app/methods/taskPolling/sync.ts', {
  '@/utils/browserLocation': {},
  '../common': {},
  '../../../stores/resource': {},
  '../auxiliaryOwnership': {}
});

test('speed-only events preserve totals and update the identified input', () => {
  const currentConversationTokens = { cumulative_input_tokens: 42 };
  const user = { role: 'user', message_id: 'msg_one', metadata: { work_timer: {} } };
  const next = { role: 'user', message_id: 'msg_two', metadata: { work_timer: {} } };
  const host = { ...syncMethods, currentConversationId: 'conv_fixture', currentConversationTokens,
    messages: [user, next], $forceUpdate() {} };
  const update = (message_id, avg_tps) => host.handleTokenUpdate({
    conversation_id: 'conv_fixture', token_speed: { message_id, avg_tps }
  });
  update('msg_missing', 24);
  assert.equal(next.metadata.token_speed, undefined);
  update('msg_one', 0);
  assert.equal(user.metadata.token_speed, undefined);
  update('msg_one', 24);
  assert.equal(user.metadata.token_speed.avg_tps, 24);
  assert.equal(user.metadata.token_speed.message_id, undefined);
  assert.equal(currentConversationTokens.cumulative_input_tokens, 42);
});

test('hidden goal continuation keeps each speed on its own assistant reply', () => {
  const source = fs.readFileSync(path.join(__dirname, '../../static/src/components/chat/ChatArea.vue'), 'utf8')
    .split('<script setup lang="ts">')[1].split('</script>')[0];
  const ast = ts.createSourceFile('ChatArea.ts', source, ts.ScriptTarget.Latest, true);
  const names = new Set(['isMultiAgentMessage', 'userHeaderSource', 'isHiddenUserMessage',
    'isEmptyAssistantMessage', 'filteredMessages', 'getFilteredMessagesSafe',
    'extractAssistantPlainText', 'formatDurationMs', 'assistantRounds', 'assistantFooters']);
  const definitions = ast.statements.filter(node => {
    if (ts.isFunctionDeclaration(node)) return names.has(node.name?.text);
    return ts.isVariableStatement(node) && node.declarationList.declarations.some(decl => names.has(decl.name.getText(ast)));
  });
  assert.equal(definitions.length, names.size);
  const code = ts.transpileModule(definitions.map(node => node.getText(ast)).join('\n') +
    '\nreturn { filteredMessages, assistantFooters };', {
    compilerOptions: { target: ts.ScriptTarget.ES2022 }
  }).outputText;
  const visibility = compile('static/src/utils/messageVisibility.ts');
  const display = compile('static/src/components/chat/assistantDisplayRuns.ts');
  const answer = (id) => ({ role: 'assistant', id, actions: [{ type: 'text', content: id }] });
  const props = { messages: [
    { role: 'user', id: 'user', metadata: { starts_work: true, token_speed: { avg_tps: 12 } } },
    answer('first'),
    { role: 'user', id: 'review', metadata: { visibility: 'compact', message_source: 'goal_review', starts_work: true } },
    answer('second')
  ] };
  const render = new Function('props', 'computed', 'getMessageVisibility', 'messageStartsWork',
    'mergeAssistantDisplayRuns', 'compactMessageDisplay', 'isActionVisible', 'userMDebug', code);
  const { filteredMessages, assistantFooters } = render(props, getter => ({ get value() { return getter(); } }),
    visibility.getMessageVisibility, visibility.messageStartsWork, display.mergeAssistantDisplayRuns,
    { value: 'hidden' }, () => true, () => {});
  assert.deepEqual(Array.from(filteredMessages.value, message => message.id), ['user', 'first', 'second']);
  assert.equal(assistantFooters.value.get(1).speed.avg_tps, 12);
  assert.equal(assistantFooters.value.has(2), false);
  props.messages[2].metadata.token_speed = { avg_tps: 26 };
  assert.equal(assistantFooters.value.get(1).speed.avg_tps, 12);
  assert.equal(assistantFooters.value.get(2).speed.avg_tps, 26);
});
