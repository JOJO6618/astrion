const test = require('node:test');
const assert = require('node:assert/strict');
const { compile, deferred, locale, noop, pinia } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');

const imports = {
  '@/locales': locale,
  '@/utils/discardResponseBody': compile('static/src/utils/discardResponseBody.ts')
};
function socket(fetch) {
  const { socketMethods } = compile('static/src/app/methods/ui/socket.ts', {
    ...imports,
    '../common': {},
    '../conversation/session': { currentConversationSession: noop },
    '../auxiliaryOwnership': { beginAuxiliaryRequest: () => () => true },
    '../../../stores/policy': {},
    '../../../stores/model': {},
    '../../../stores/personalization': {},
    './shared': { isConnectionDiagEnabled: () => false, connectionDiag: noop }
  }, { fetch, document: { visibilityState: 'hidden' }, window: { setTimeout: noop } });
  return { ...socketMethods, isConnected: true };
}
function task(fetch, setTimeout = noop) {
  const { useTaskStore } = compile('static/src/stores/task.ts', {
    ...imports, pinia,
    '../app/methods/common': { debugLog: noop, goalModeDebugLog: noop },
    './taskPolling': compile('static/src/stores/taskPolling.ts', {
      '@/utils/hostFileAttachments': compile('static/src/utils/hostFileAttachments.ts')
    })
  }, { fetch, setTimeout, DOMException, window: {} });
  return Object.assign(useTaskStore(), { currentTaskId: 'A' });
}
function tracked(status = 200, cancel = noop) {
  const counts = { reads: 0, cancels: 0 };
  const response = {
    ok: status === 200, status,
    body: { cancel() { counts.cancels++; return cancel(); } },
    async json() {
      counts.reads++;
      return { success: true, data: { task_id: 'A', status: 'running', events: [], next_offset: 1 } };
    }
  };
  return { response, counts };
}

test('heartbeat releases every response and preserves disconnect/recovery thresholds', async () => {
  const host = socket(() => current.response);
  let current;
  for (const [code, connected] of [[200,true],[503,true],[503,true],[503,false],[200,true]]) {
    current = tracked(code);
    await host.checkConnectionHealth();
    assert.deepEqual(current.counts, { reads: 0, cancels: 1 });
    assert.equal(host.isConnected, connected);
    assert.equal(host.connectionHeartbeatLastStatusCode, code);
    assert.equal(host.connectionHeartbeatInFlight, false);
  }
});

test('absent, throwing, rejected and stalled streams never replace the HTTP result', { timeout: 2000 }, async () => {
  for (const cancel of [null, () => { throw Error('closed'); }, () => Promise.reject(Error('closed')), () => new Promise(noop)]) {
    for (const status of [200, 503]) {
      const host = socket(() => ({ status, ok: status === 200, body: cancel && { cancel } }));
      await host.checkConnectionHealth();
      assert.equal(host.connectionHeartbeatLastError, status === 200 ? '' : 'Error: HTTP 503');
      assert.equal(host.connectionHeartbeatInFlight, false);
    }
  }
});

test('stopping during an in-flight heartbeat still releases the late response without rescheduling', async () => {
  const pending = deferred();
  const host = socket(() => pending.promise);
  const response = new Response('ok');
  host.startConnectionHeartbeat();
  host.stopConnectionHeartbeat();
  pending.resolve(response);
  await new Promise(setImmediate);
  assert.equal(response.bodyUsed, true);
  assert.equal(host.connectionHeartbeatInFlight, false);
  assert.equal(host.connectionHeartbeatActive, false);
  assert.equal(host.connectionHeartbeatTimer, undefined);
});

test('status, task poll and task cancellation read successes and discard HTTP errors exactly once', async () => {
  for (const status of [200, 503]) {
    const expected = status === 200 ? { reads: 1, cancels: 0 } : { reads: 0, cancels: 1 };
    const snapshot = tracked(status), poll = tracked(status), cancellation = tracked(status);
    const host = socket(() => snapshot.response);
    let applied = 0;
    host.applyStatusSnapshot = () => applied++;
    await host.fetchStatusSnapshot();
    assert.equal(applied, expected.reads);
    assert.deepEqual(snapshot.counts, expected);
    const store = task(url => url.endsWith('/cancel') ? cancellation.response : poll.response);
    await store.pollTaskEvents(noop);
    assert.equal(store.lastEventIndex, expected.reads);
    assert.deepEqual(poll.counts, expected);
    if (status === 200) await store.cancelTask();
    else await assert.rejects(store.cancelTask(), /stores.cancelTaskFailed/);
    assert.deepEqual(cancellation.counts, expected);
  }
});

test('a stale response is discarded without touching the replacement request', async () => {
  const old = deferred(), fresh = deferred();
  const stale = tracked(404), current = tracked();
  const queue = [old, fresh];
  const store = task(() => queue.shift().promise);
  const first = store.pollTaskEvents(noop);
  store.stopPolling();
  store.currentTaskId = 'A';
  const next = store.pollTaskEvents(noop);
  const controller = store.pollingAbortController;
  old.resolve(stale.response);
  await first;
  assert.deepEqual(stale.counts, { reads: 0, cancels: 1 });
  assert.equal(store.pollingAbortController, controller);
  assert.equal(store.pollingInFlight, true);
  fresh.resolve(current.response);
  await next;
  assert.deepEqual(current.counts, { reads: 1, cancels: 0 });
  assert.equal(store.lastEventIndex, 1);
});

test('response racing timeout is discarded and timeout retains priority over a late 404', async () => {
  const pending = deferred(), late = tracked(404);
  let expire;
  const store = task(() => pending.promise, callback => { expire = callback; });
  const poll = store.pollTaskEvents(noop);
  expire();
  pending.resolve(late.response);
  await poll;
  assert.deepEqual(late.counts, { reads: 0, cancels: 1 });
  assert.equal(store.currentTaskId, 'A');
  assert.match(store.pollingError, /timed out/);
});
