const test = require('node:test');
const assert = require('node:assert/strict');
const { EventEmitter } = require('node:events');
const { compile, deferred } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');
const drain = () => new Promise(resolve => setImmediate(resolve));

function fixture({ focus = 'external', supported = true, claim } = {}) {
  const notices = [], posts = [], routes = [], timers = [], app = new EventEmitter();
  const BaseWindow = { getFocusedWindow: () => focus === 'external' ? null : { kind: focus } };
  class Notification extends EventEmitter {
    static isSupported() { return supported; }
    constructor(options) { super(); this.options = options; notices.push(this); }
    show() { this.emit('show'); }
    close() { this.closed = true; this.emit('close'); }
  }
  const { startAstaNotifications } = compile('desktop-electron/src/asta-notifications.js', {
    electron: { app, BaseWindow, Notification, session: { defaultSession: { fetch: async (url, options) => {
      if (url.endsWith('/api/csrf-token')) return { json: async () => ({ token: 'fixture-csrf' }) };
      posts.push({ url, body: JSON.parse(options.body), headers: options.headers });
      if (url.endsWith('/claim')) return { ok: true, json: async () => claim ? claim() : ({ success: true, enabled: true, data: [{ id: 'notice-one', token: 'lease', title: 'Asta', body: 'Delivered message' }] }) };
      return { ok: true, json: async () => ({ success: true }) };
    } } } }
  }, { setTimeout: fn => { timers.push(fn); return fn; }, clearTimeout: () => {} });
  const stop = startAstaNotifications(8093, route => routes.push(route));
  return { notices, posts, routes, timers, app, stop };
}

test('desktop Asta notifications use leased ack and click opens the persistent assistant', async () => {
  const f = fixture(); await drain();
  assert.equal(f.notices.length, 1);
  const ack = f.posts.find(row => row.url.endsWith('/notice-one/ack'));
  assert.equal(ack.body.token, 'lease');
  assert.equal(ack.headers['X-CSRF-Token'], 'fixture-csrf');
  f.notices[0].emit('click'); assert.deepEqual(f.routes, ['/asta']);
  f.stop();
});

test('foreground windows still get native notifications', async () => {
  for (const focus of ['asta', 'astrion', 'detached']) {
    const f = fixture({ focus }); await drain();
    assert.equal(f.notices.length, 1);
    assert.deepEqual(f.posts.find(row => row.url.endsWith('/ack')).body, { token: 'lease' });
    f.stop();
  }
});

test('unavailable native transport records its failure', async () => {
  const f = fixture({ supported: false }); await drain();
  assert.equal(f.notices.length, 0);
  assert.equal(f.posts.find(row => row.url.endsWith('/ack')).body.error, 'Native notifications unavailable');
  f.stop();
});

test('disable and quit close live native notices, and late claim after stop creates none', async () => {
  let enabled = true;
  const f = fixture({ claim: () => ({ success: true, enabled, data: enabled ? [{ id: 'live', token: 'lease', title: 'Asta', body: 'message' }] : [] }) });
  await drain(); enabled = false; await f.timers.shift()(); await drain();
  assert.equal(f.notices[0].closed, true); f.app.emit('before-quit');
  const pending = deferred(); const late = fixture({ claim: () => pending.promise });
  await drain(); late.stop(); pending.resolve({ success: true, enabled: true, data: [{ id: 'late', token: 'lease' }] });
  await drain(); assert.equal(late.notices.length, 0); assert.equal(late.timers.length, 0);
});
