import assert from 'node:assert/strict';
import { test } from 'node:test';
import { computed, effectScope, nextTick, reactive, ref, watch } from 'vue';
import { compile, noop } from '../2026-10-07_运行对话快照/ts_fixture.cjs';
import {
  conversationTitleDeadline,
  useConversationTitle
} from '../../static/src/composables/useConversationTitle.ts';

const start = Date.parse('2026-11-30T09:12:28Z');
const deadline = start + 60_000;

function fixture(t, initial = {}, { now = start, reducedMotion = false } = {}) {
  t.mock.timers.enable({ apis: ['Date', 'setTimeout', 'setInterval'], now });
  globalThis.window = {
    setTimeout: (...args) => setTimeout(...args),
    clearTimeout: (...args) => clearTimeout(...args),
    setInterval: (...args) => setInterval(...args),
    clearInterval: (...args) => clearInterval(...args),
    matchMedia: () => ({ matches: reducedMotion })
  };
  globalThis.document = { hidden: false };
  const view = reactive({
    identity: 'workspace:conversation',
    title: 'First message',
    waitUntil: deadline,
    newConversation: 'New Chat',
    ...initial
  });
  const scope = effectScope();
  t.after(() => {
    scope.stop();
    delete globalThis.window;
    delete globalThis.document;
  });
  const text = scope.run(() => useConversationTitle(() => ({ ...view })));
  async function update(patch) {
    Object.assign(view, patch);
    await nextTick();
  }
  return { text, update, tick: (ms) => t.mock.timers.tick(ms) };
}

test('the 60-second deadline is independent of the timestamp format', () => {
  assert.equal(conversationTitleDeadline(start / 1000), deadline);
  assert.equal(conversationTitleDeadline(start), deadline);
  assert.equal(conversationTitleDeadline(new Date(start).toISOString()), deadline);
  assert.equal(conversationTitleDeadline(undefined), 0);
});

test('a confirmed title types immediately and cancels the first-message fallback', async (t) => {
  const view = fixture(t);
  view.tick(2_000);
  assert.equal(view.text.value, 'New Chat');
  await view.update({ title: 'Generated', waitUntil: 0 });
  assert.equal(view.text.value, 'New Chat');
  for (let frame = 0; frame <= 'New Chat'.length; frame++) view.tick(32);
  assert.equal(view.text.value, 'G');
  for (let frame = 0; frame < 'Generated'.length; frame++) view.tick(32);
  assert.equal(view.text.value, 'Generated');
  view.tick(60_000);
  assert.equal(view.text.value, 'Generated');
});

test('restoring a pending conversation only waits until the original deadline', async (t) => {
  const view = fixture(t, {}, { now: start + 40_000 });
  view.tick(19_999);
  assert.equal(view.text.value, 'New Chat');
  view.tick(1);
  assert.equal(view.text.value, 'First message');
  await view.update({ title: 'Late title', waitUntil: 0 });
  assert.equal(view.text.value, 'Late title');
});

test('Chat uses the saved first message when the server still returns the default title', async (t) => {
  const view = fixture(t, { identity: '', title: '', waitUntil: 0 });
  const firstLine = '🚀'.repeat(80);
  const chat = reactive({
    cid: 'chat',
    document: {
      title: '新对话',
      created_at: new Date(start).toISOString(),
      metadata: {},
      messages: [{ role: 'user', content: `${firstLine} extra text\r\nsecond line` }]
    }
  });
  const emptyStore = () => ({});
  const { useChatPage } = compile('static/src/chat/useChatPage.ts', {
    vue: { computed, reactive, ref, watch, onBeforeUnmount: noop, onMounted: noop },
    '@/locales': { t: () => 'New Chat' },
    './useChat': { useChat: () => chat },
    './useChatDraft': { useChatDraft: emptyStore },
    './api': {}, './types': compile('static/src/chat/types.ts'), './handoff': {}, './display': {},
    '@/utils/avatarStatus': {}, '@/utils/taskErrorToast': {}, '@/utils/modelGroups': {},
    '@/utils/reasoningStops': {}, '@/app/methods/ui/desktopView': {},
    '@/components/chrome/desktopSidebarBridge': { hasDesktopSidebar: () => false },
    '@/stores/conversationTabs': { useConversationTabsStore: emptyStore },
    '@/stores/conversation': { useConversationStore: emptyStore },
    '@/stores/ui': { useUiStore: emptyStore },
    '@/stores/personalization': { usePersonalizationStore: emptyStore },
    '@/stores/model': { useModelStore: emptyStore }
  }, { window: { location: { pathname: '/chat/chat' }, innerWidth: 1024 } });
  const scope = effectScope();
  t.after(() => scope.stop());
  const page = scope.run(useChatPage);
  await view.update({
    identity: chat.cid,
    title: page.headerTitle.value,
    waitUntil: page.titleWaitUntil.value
  });
  view.tick(59_999);
  assert.equal(view.text.value, 'New Chat');
  view.tick(1);
  assert.equal(view.text.value, firstLine);
});

test('switching conversations cancels the previous fallback and shows a saved title immediately', async (t) => {
  const view = fixture(t);
  await view.update({ identity: 'another-conversation', title: 'Saved title', waitUntil: 0 });
  assert.equal(view.text.value, 'Saved title');
  view.tick(60_000);
  assert.equal(view.text.value, 'Saved title');
});

test('a just-created Chat can animate a title already present in its first response', async (t) => {
  const view = fixture(t, { identity: '', title: '', waitUntil: 0 });
  await view.update({ identity: 'new-chat', title: 'Generated', animateOnCreation: true });
  assert.equal(view.text.value, 'New Chat');
  view.tick(32);
  assert.equal(view.text.value, 'New Cha');
});

test('reduced motion shows the confirmed title immediately even if the text matches the fallback', async (t) => {
  const view = fixture(t, {}, { reducedMotion: true });
  await view.update({ waitUntil: 0 });
  assert.equal(view.text.value, 'First message');
});
