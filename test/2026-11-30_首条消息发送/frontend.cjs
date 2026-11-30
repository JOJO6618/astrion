const assert = require('node:assert/strict');
const { test } = require('node:test');
const { randomUUID } = require('node:crypto');
const { compile, deferred, noop, locale } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');
const { fixture, tab, flush, answer } = require('../2026-11-14_桌面多视图/frontend/fixture.cjs');

test('task index and bootstrap titles update local lists without a navigation write', () => {
  const lists = [], commands = [];
  const {titleMethods} = compile('static/src/app/methods/taskPolling/title.ts', {
    '../common':{debugLog:noop}, '../../../stores/conversation':{useConversationStore: () => ({
      updateConversationTitle: (...args) => { lists.push(args); return false; }
    })}, '../../../stores/conversationTabs':{useConversationTabsStore: () => ({
      updateTitle: (...args) => commands.push(args)
    })}, '../auxiliaryOwnership':{}, '../conversation/session':{}
  });
  const host = {
    isPlaceholderConversationTitle: () => false, currentHostWorkspaceId: 'ws',
    currentConversationId: 'conv_A', currentConversationTitle: 'first message',
    conversationTitleWaitUntil: Date.now() + 60_000, $forceUpdate: noop
  };
  const apply = (title, source) => titleMethods.applyConversationTitleUpdate.call(host, 'conv_A', title, source);
  apply('first message', 'task-index');
  apply('first message', 'snapshot');
  apply('title', 'task-event');
  apply('first message', 'task-index');
  assert.equal(host.conversationTitleWaitUntil, 0);
  assert.equal(host.currentConversationTitle, 'title');
  assert.equal(lists.length, 4);
  assert.deepEqual(commands, [['conv_A','title','ws']]);
});

test('title updates drop unchanged and missing tabs, coalesce changes and never delay bind', async () => {
  const f = fixture();
  const tabs = [tab('existing', 'conv_A'), tab('source')];
  f.store.applyServerSnapshot(f.state(1, tabs, 'source'), 1);
  await f.store.updateTitle('A', 'conv_A', 'ws1');
  await f.store.updateTitle('B', 'missing', 'ws1');
  await f.store.updateTitle('A', 'wrong workspace', 'ws2');
  assert.equal(f.requests.length, 0);
  const write = f.store.updateTitle('A', 'first update', 'ws1');
  await f.store.updateTitle('A', 'second update', 'ws1');
  await f.store.updateTitle('A', 'last update', 'ws1');
  const bind = f.store.bindConversation('source', 'ws1', 'conv_B', 'new');
  await flush();
  const command = i => JSON.parse(f.requests[i].options.body);
  assert.deepEqual([command(0).action, command(1).action], ['title', 'bind']);
  const respond = i => answer(f.requests[i], {success: true, result: {bound:true}, state: f.state(i + 2, tabs, 'source')});
  respond(1);
  await bind;
  respond(0);
  await flush();
  assert.equal(command(2).payload.title, 'last update');
  respond(2);
  await write;
  assert.equal(f.requests.length, 3);
});

function firstSend() {
  const sessions = compile('static/src/app/methods/conversation/session.ts');
  const host = {
    messages: [], inputMessage: 'hello', currentConversationId: null,
    currentHostWorkspaceId: 'ws', currentMessageIndex: -1, isConnected: true,
    newConversationSettingsReady: true, captureComposerDraftSubmission: () => ({}),
    completeComposerDraftSubmission() { this.inputMessage = ''; },
    captureDesktopCreationTab: () => ({key:'source', workspaceId:'ws'}),
    adoptComposerDraftConversation: noop, stripConversationPrefix: id => id,
    chatAddUserMessage(content, images, videos, refs, source, metadata) {
      const message = { role: 'user', content, images, videos, metadata };
      this.messages.push(message);
      return message;
    },
    chatStartAssistantMessage() { this.currentMessageIndex = this.messages.push({role:'assistant'}) - 1; },
    selectedImages: ['image'], selectedFiles: ['file'], uiPushToast: noop,
    enterConversation: async () => ({success:true})
  };
  const session = sessions.beginConversationSession(host, '', 'ws');
  const requests = [], binds = [], attachments = [], titleUpdates = [];
  const tabs = {
    bindConversation(...args) {
      const pending = deferred();
      binds.push({ ...pending, args });
      return pending.promise;
    },
    updateTitle(...args) { titleUpdates.push(args); }
  };
  const tabStore = {useConversationTabsStore: () => tabs};
  const owner = {
    MessageRejectedError: class extends Error {},
    ensureMessageSession: () => session,
    postMessageTask(_session, body) { const p = deferred(); requests.push({body,...p}); return p.promise; },
    attachMessageTask(...args) { attachments.push(args); }
  };
  const first = compile('static/src/app/methods/message/firstMessage.ts', {
    '@/locales': locale, '../../../stores/conversationTabs': tabStore,
    '../../../stores/conversation': {useConversationStore: () => ({recordFirstMessage: noop})},
    '../../../stores/personalization': {usePersonalizationStore: () => ({form:{}})},
    '../../../stores/taskPolling': compile('static/src/stores/taskPolling.ts', {
      '@/utils/hostFileAttachments': {hostFileAttachments: () => []}
    }), './ownership': owner, '../conversation/session': sessions
  }, {crypto:{randomUUID}, history:{replaceState:noop}});
  const send = compile('static/src/app/methods/message/send.ts', {
    '../../../stores/conversationTabs': tabStore, '../common': {}, '@/locales': locale,
    '../../../stores/model': {useModelStore: () => ({currentModel:{supportsImage:true}})},
    './firstMessage':first, './shared':{extractSkillRefsFromMessage: () => []},
    '../../../stores/preview': {usePreviewStore: () => ({resetAutoOpen:noop})},
    './ownership':owner, './controls':{messageControlMethods:{}},
    '../ui/newConversation': {captureNewConversationSettings: () => ({model_key:'original'})},
    '../conversation/session':sessions
  });
  Object.assign(host, send.sendMethods);
  return {host, session, sessions, requests, binds, attachments, titleUpdates};
}

test('one bubble before any response, plus binding-only retry after task acceptance', async () => {
  const f = firstSend();
  const sent = f.host.sendMessage();
  const [bubble] = f.host.messages;
  assert.equal(bubble.deliveryState, 'sending');
  assert.equal(bubble.content, 'hello');
  assert.deepEqual(Array.from(bubble.images), ['image']);
  assert.deepEqual(Array.from(bubble.metadata.files), ['file']);
  assert.equal(f.host.inputMessage, '');
  assert.equal(await f.host.sendMessage(), false);
  assert.equal(f.requests.length, 1);
  f.host.inputMessage = 'next draft';
  f.requests[0].resolve({conversation_id:'conv_A', task_id:'T'});
  await flush();
  assert.equal(f.attachments.length, 1);
  assert.equal(bubble.deliveryState, undefined);
  f.binds[0].reject(new Error('offline'));
  assert.equal(await sent, true);
  assert.equal(bubble.deliveryState, 'sync-failed');
  const retry = bubble.retryDelivery();
  assert.equal(f.binds[1].args[3], 'common.newConversation');
  f.host.currentConversationTitle = 'Generated title';
  f.host.conversationTitleWaitUntil = 0;
  f.binds[1].resolve({bound:true});
  await retry;
  assert.deepEqual(f.titleUpdates, [['conv_A', 'Generated title', 'ws']]);
  assert.equal(f.host.inputMessage, 'next draft');
  assert.equal(f.requests.length, 1);
  assert.equal(f.attachments.length, 1);
  assert.equal(f.host.messages.length, 2);
  assert.equal(bubble.deliveryState, undefined);
});

test('lost response retries identical input, restores accepted history and preserves the next draft', async () => {
  const f = firstSend();
  const sent = f.host.sendMessage();
  const [bubble] = f.host.messages;
  f.requests[0].reject(new TypeError('network error'));
  await sent;
  assert.equal(bubble.deliveryState, 'unconfirmed');
  f.host.inputMessage = 'another draft';
  assert.equal(await f.host.sendMessage(), false);
  assert.equal(f.host.messages.length, 1);
  let restored = false;
  f.host.enterConversation = async id => { restored = id; return {success:true}; };
  const retry = bubble.retryDelivery();
  await bubble.retryDelivery();
  assert.equal(f.requests.length, 2);
  assert.equal(f.requests[1].body, f.requests[0].body);
  f.requests[1].resolve({conversation_id:'conv_A', task_id:'T', replayed:true});
  await flush();
  f.binds[0].resolve({bound:true});
  await retry;
  assert.equal(restored, 'conv_A');
  assert.equal(f.attachments.length, 0);
  assert.equal(f.host.inputMessage, 'another draft');
});

test('leaving the view during admission cannot bind or subscribe a different tab', async () => {
  const f = firstSend();
  const sent = f.host.sendMessage();
  f.sessions.leaveConversationSession(f.host);
  f.requests[0].resolve({conversation_id:'conv_A',task_id:'T'});
  assert.equal(await sent, false);
  assert.equal(f.host.currentConversationId, null);
  assert.equal(f.attachments.length, 0);
  assert.equal(f.binds.length, 0);
});
