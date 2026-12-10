const test = require('node:test');
const assert = require('node:assert/strict');
const { compile, deferred } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');
const { createPinia, setActivePinia, defineStore } = require('pinia');

function fixture() {
  setActivePinia(createPinia());
  const calls = [];
  const storage = new Map();
  const mod = compile('static/src/stores/asta.ts', {
    pinia: { defineStore }, '@/locales': { t: key => key }
  }, {
    Headers, window: {}, crypto: require('node:crypto').webcrypto,
    localStorage: { getItem: key => storage.get(key), setItem: (key, value) => storage.set(key, value) },
    fetch: (url, options) => { const pending = deferred(); calls.push({ url, options, ...pending }); return pending.promise; }
  });
  return { store: mod.useAstaStore(), calls };
}
function reply(call, body, ok = true) {
  call.resolve({ ok, statusText: 'fixture failure', json: async () => body });
}
const row = (text, extra = {}) => ({ id: 'one', role: 'assistant', type: 'text', text, status: 'sent', sequence: 1, created_at: 1, ...extra });
const page = (revision, messages = []) => ({ revision, messages, before: 1, has_more: false });
const tick = () => new Promise(resolve => setImmediate(resolve));

test('failed initial history retries the bounded page', async () => {
  const { store, calls } = fixture();
  const first = store.history(); calls[0].reject(new Error('offline'));
  await assert.rejects(first, /offline/);
  const retry = store.changes();
  assert.equal(calls[1].url, '/api/asta/messages?limit=24');
  reply(calls[1], page(9, [row('latest')])); await retry;
  assert.equal(store.historyReady, true); assert.equal(store.revision, 9);
});

test('invalidated history and changes cannot write the new timeline', async () => {
  const { store, calls } = fixture();
  const old = store.history(); store.invalidateTimeline();
  const fresh = store.history(); reply(calls[1], page(20, [row('new')])); await fresh;
  reply(calls[0], page(10, [row('old')])); await old;
  const change = store.changes(); store.invalidateTimeline();
  reply(calls[2], page(21, [row('retired')])); await change;
  assert.equal(store.messages[0].text, 'new'); assert.equal(store.revision, 20);
});

test('older change response cannot overwrite newer history rows', async () => {
  const { store, calls } = fixture(); store.historyReady = true; store.revision = 1;
  const change = store.changes(); const history = store.history();
  reply(calls[1], page(3, [row('new')])); await history;
  reply(calls[0], page(2, [row('stale')])); await change;
  assert.equal(store.messages[0].text, 'new'); assert.equal(store.revision, 3);
});

test('answering a card preserves the composer and stable pending id', async () => {
  const { store, calls } = fixture();
  store.draft = { text: 'unfinished', media: [{ kind: 'image', media_id: 'photo' }], files: ['report.pdf'], pendingId: 'retry-id' };
  const before = JSON.stringify(store.draft);
  const answer = store.answer('question', 1);
  await tick(); reply(calls[0], { message: row('choice', { role: 'user' }), card_message: row('question', { id: 'question', answer: 1 }) });
  await tick(); reply(calls[1], page(2)); await answer;
  assert.equal(JSON.stringify(store.draft), before);
});

test('send failure reuses id and a concurrent accepted row stays sent', async () => {
  const { store, calls } = fixture(); store.draft.text = 'hello';
  const first = store.send(); await tick(); calls[0].reject(new Error('offline')); await first;
  const id = store.draft.pendingId; assert.ok(id); assert.equal(store.messages[0].status, 'failed');
  const retry = store.send(); await tick();
  assert.equal(JSON.parse(calls[1].options.body).message_id, id);
  store.merge([row('hello', { id, role: 'user', sequence: 7 })], 7);
  calls[1].reject(new Error('response lost')); await retry;
  assert.equal(store.messages[0].status, 'sent'); assert.equal(store.messages[0].sequence, 7);
  assert.equal(store.draft.pendingId, id);
});

test('old snapshot response cannot overwrite configured settings', async () => {
  const { store, calls } = fixture();
  const load = store.load(); const save = store.configure({ enabled: false }); await tick();
  reply(calls[1], { name: 'configured', settings: { enabled: false } }); await save;
  reply(calls[0], { name: 'stale', settings: { enabled: true } }); await load;
  assert.equal(store.snapshot.name, 'configured'); assert.equal(store.snapshot.settings.enabled, false);
});

test('Asta browser uses persisted tab scope and schedules has none', () => {
  const { browserScopeForNavigation, browserConversationPage } = compile('static/src/components/browser/browserScope.ts');
  const scope = require('vue').reactive({ mode: 'agent', workspace: 'asta', conversation: 'stable' });
  const state = { hydrated: true, ownsView: true, viewTab: { kind: 'page', pageType: 'asta', browserScope: scope } };
  const plain = browserScopeForNavigation(state, '/asta', null);
  assert.notEqual(plain, scope);
  assert.deepEqual(structuredClone(plain), { mode: 'agent', workspace: 'asta', conversation: 'stable' });
  assert.equal(browserConversationPage('/schedules'), false);
  assert.equal(browserScopeForNavigation(state, '/schedules', null), null);
  state.ownsView = false; assert.equal(browserScopeForNavigation(state, '/asta', null), null);
});

test('notifications acknowledge later rows after one ack fails, including /asta/', async () => {
  let mounted; let unmount; const acknowledged = []; const toasts = [];
  const { useAstaNotifications } = compile('static/src/composables/useAstaNotifications.ts', {
    vue: { onMounted: callback => { mounted = callback; }, onBeforeUnmount: callback => { unmount = callback; } },
    '@/stores/ui': { useUiStore: () => ({ pushToast: value => toasts.push(value) }) },
    '@/stores/asta': { astaApi: async path => {
      if (path.endsWith('/claim')) return { data: [{ id: 'a' }, { id: 'b' }] };
      acknowledged.push(path); if (path.includes('/a/')) throw new Error('offline'); return {};
    } }
  }, { window: { location: { pathname: '/asta/' } }, document: { visibilityState: 'visible' } });
  useAstaNotifications(); mounted(); await tick();
  assert.equal(acknowledged.length, 2); assert.equal(toasts.length, 0); unmount();
});

test('concurrent settings edits are saved in order instead of discarded', async () => {
  const { store, calls } = fixture();
  const first = store.configure({ notifications: false });
  const second = store.configure({ model: 'new-model' });
  await tick(); assert.equal(calls.length, 1); assert.equal(store.saving, true);
  reply(calls[0], { settings: { notifications: false, model: 'old-model' } });
  assert.equal(await first, true); await tick(); assert.equal(calls.length, 2); assert.equal(store.saving, true);
  assert.equal(JSON.parse(calls[1].options.body).model, 'new-model');
  reply(calls[1], { settings: { notifications: false, model: 'new-model' } });
  assert.equal(await second, true); assert.equal(store.saving, false);
  assert.equal(store.snapshot.settings.notifications, false); assert.equal(store.snapshot.settings.model, 'new-model');
});

test('a durable card answer stays successful when subsequent changes fails', async () => {
  const { store, calls } = fixture(); store.historyReady = true;
  const answer = store.answer('question', 0); await tick();
  reply(calls[0], { message: row('answer', { id: 'answer', role: 'user', text: 'First choice' }), card_message: row('question', { id: 'question', answer: 0 }) });
  await tick(); assert.equal(store.messages.find(row => row.id === 'question').answer, 0); calls[1].reject(new Error('changes offline')); await answer;
  assert.equal(store.messages.find(row => row.id === 'question').answer, 0);
  const retry = store.changes(); reply(calls[2], page(3)); await retry;
  assert.equal(store.revision, 3);
});

test('concurrent load callers wait for the same request and observe failure', async () => {
  const { store, calls } = fixture();
  const first = store.load(); const second = store.load(); assert.equal(calls.length, 1);
  calls[0].reject(new Error('offline'));
  assert.equal(await first, false); assert.equal(await second, false); assert.equal(store.error, 'offline');
});
