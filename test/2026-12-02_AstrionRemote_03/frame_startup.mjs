import assert from 'node:assert/strict';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { runInNewContext } from 'node:vm';
import { MessageChannel, receiveMessageOnPort } from 'node:worker_threads';

const source = await readFile(new URL('../../backend-rust/remote-relay/site/frame.js', import.meta.url), 'utf8');
const origin = 'https://relay.example';
const nonce = '12345678-1234-1234-1234-123456789abc';
const assets = `/d/${'1'.repeat(32)}/.astrion/assets/${'a'.repeat(43)}/`;

// Use the port transferred by the actual bootstrap. The fixture controls only
// the known mount point, document readiness and delivery of DOM changes.
async function start(t, { rootId = 'app', staticContent = false, duringWrite } = {}) {
  const window = new EventTarget();
  const document = new EventTarget();
  const observers = new Set();
  const root = { firstChild: null, firstElementChild: null };
  const staticHtml = staticContent ? '<main>Astrion</main>' : '';
  const html = rootId ? `<div id="${rootId}"></div>` : staticHtml;
  let written = false;
  let port;
  const parsed = once(document, 'readystatechange', { signal: AbortSignal.timeout(2000) });
  t.after(() => port?.close());

  function emit(type, props = {}) {
    const event = new Event(type);
    for (const [key, value] of Object.entries(props)) Object.defineProperty(event, key, { value });
    window.dispatchEvent(event);
  }
  function mutate() {
    for (const observer of [...observers]) observer.callback([]);
  }
  Object.assign(document, {
    readyState: 'loading',
    open() { this.body = null; },
    write(markup) {
      assert.equal(markup, html);
      written = true;
      this.body = { firstElementChild: rootId ? root : (staticContent ? { tagName: 'MAIN' } : null) };
      duringWrite?.(emit);
    },
    close() {
      this.readyState = 'complete';
      this.dispatchEvent(new Event('readystatechange'));
    },
    querySelector(selector) {
      return written && rootId && selector.split(/,\s*/).includes('#' + rootId) ? root : null;
    }
  });
  class Observer {
    constructor(callback) { this.callback = callback; }
    observe(target) { assert.equal(target, document); observers.add(this); }
    disconnect() { observers.delete(this); }
  }
  const parent = {
    postMessage(message, target, [transferred]) {
      assert.equal(target, origin);
      assert.equal(message.type, 'astrion.ready');
      assert.equal(message.nonce, nonce);
      port = transferred;
    }
  };
  window.parent = parent;
  window.fetch = () => { throw new Error('unexpected network request'); };
  runInNewContext(source, {
    window, document, parent, URL, MessageChannel, MutationObserver: Observer, AbortController,
    location: new URL(`/new#astrion-frame=${nonce}`, origin),
    history: { pushState() {}, replaceState() {} }, addEventListener: window.addEventListener.bind(window)
  }, { filename: 'frame.js' });
  assert.ok(port);
  port.postMessage({ type: 'init', path: '/new', html, assets, local: [], session: [] });
  await parsed;
  function messages() {
    const values = [];
    let packet;
    while ((packet = receiveMessageOnPort(port))) values.push(packet.message);
    return values;
  }
  return { root, mutate, emit, messages };
}

test('an empty or comment-only Vue root waits for the first rendered element', async (t) => {
  for (const rootId of ['app', 'auth-app', 'admin-policy-app', 'chrome-app', 'browser-window-app']) {
    const frame = await start(t, { rootId });
    assert.deepEqual(frame.messages(), [], rootId);
    frame.root.firstChild = { nodeType: 8 };
    frame.mutate();
    assert.deepEqual(frame.messages(), [], rootId);
    frame.root.firstElementChild = { tagName: 'MAIN' };
    frame.mutate();
    frame.mutate();
    frame.emit('vite:preloadError');
    assert.deepEqual(frame.messages(), [{ type: 'mounted' }], rootId);
  }
});

test('a static document with content mounts and an empty document keeps waiting', async (t) => {
  const ready = await start(t, { rootId: null, staticContent: true });
  assert.deepEqual(ready.messages(), [{ type: 'mounted' }]);
  const empty = await start(t, { rootId: null });
  assert.deepEqual(empty.messages(), []);
});

for (const [name, target] of [
  ['main.js', { tagName: 'SCRIPT', src: origin + assets + 'dist/main.js?private=1' }],
  ['main.css', { tagName: 'LINK', rel: 'stylesheet', href: origin + assets + 'dist/main.css#private' }]
]) {
  test(`a ${name} failure during document.write reports only the basename, once`, async (t) => {
    const frame = await start(t, { duringWrite: (emit) => emit('error', { target }) });
    frame.emit('error', { target });
    frame.root.firstElementChild = { tagName: 'MAIN' };
    frame.mutate();
    const events = frame.messages();
    assert.equal(events.length, 1);
    assert.equal(events[0].type, 'failed');
    assert.ok(events[0].message.includes(`（${name}）`));
    assert.doesNotMatch(events[0].message, /https:|private|\.astrion/);
  });
}

test('Vite preload and dynamic-import errors end startup with a single failure', async (t) => {
  for (const type of ['vite:preloadError', 'unhandledrejection']) {
    const frame = await start(t);
    const props = { reason: new Error('Failed to fetch dynamically imported module') };
    frame.emit(type, props);
    frame.emit(type, props);
    const events = frame.messages();
    assert.equal(events.length, 1);
    assert.equal(events[0].type, 'failed');
    assert.match(events[0].message, /模块/);
  }
});
