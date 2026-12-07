import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

const script = await readFile(new URL('../../backend-rust/remote-relay/site/view.js', import.meta.url), 'utf8');
const mount = '/d/' + '1'.repeat(32) + '/';
const origin = 'https://relay.example';

async function runViewer(hostReply) {
  const notice = { hidden: false };
  const status = { textContent: '' };
  const result = { notice, status, paths: [], frames: [] };
  const location = new URL(mount, origin);
  const timers = new Map();
  const listeners = new Map();
  const globals = {
    location, URL, URLSearchParams, Headers, AbortController, crypto,
    window: { addEventListener(name, callback) { listeners.set(name, callback); } },
    history: { replaceState(_state, _title, address) { location.href = new URL(address, origin); } },
    setTimeout(callback) { const id = timers.size + 1; timers.set(id, callback); return id; },
    clearTimeout(id) { timers.delete(id); },
    document: {
      getElementById: (id) => id === 'notice' ? notice : status,
      createElement: () => ({ contentWindow: {}, setAttribute() {}, remove() { this.removed = true; } }),
      body: { append: (frame) => result.frames.push(frame) }
    },
    fetch: async (address) => {
      const url = new URL(address, origin);
      if (url.pathname === mount + '.astrion/context') return Response.json({ view: 'test' });
      assert.equal(url.pathname, mount + '.astrion/http');
      const path = url.searchParams.get('path');
      result.paths.push(path);
      const [status, target] = hostReply(path);
      const headers = { 'x-astrion-host-status': String(status), 'content-type': 'text/html' };
      if (target !== undefined) headers['x-astrion-host-location'] = target;
      return new Response('<main>Astrion</main>', { status: 200, headers });
    }
  };
  await runInNewContext(`(async () => {${script}\n})()`, globals);
  function connectFrame() {
    const frame = result.frames.at(-1);
    const nonce = new URLSearchParams(new URL(frame.src).hash.slice(1)).get('astrion-frame');
    const port = { postMessage(init) { assert.equal(init.type, 'init'); }, close() {} };
    listeners.get('message')({
      source: frame.contentWindow, origin: 'null', ports: [port], data: { type: 'astrion.ready', nonce }
    });
    return (data) => port.onmessage({ data });
  }
  return { ...result, location, timers, connectFrame };
}

test('the final Host page owns the visible URL and frame URL after a redirect', async () => {
  const view = await runViewer((path) => path === '/' ? [302, '/new?tab=1'] : [200]);
  assert.deepEqual(view.paths, ['/', '/new?tab=1']);
  // The visible URL commits only after the replacement has mounted.
  assert.equal(view.location.pathname + view.location.search, mount);
  view.connectFrame()({ type: 'mounted' });
  assert.equal(view.location.pathname + view.location.search, mount + 'new?tab=1');
  const frame = new URL(view.frames[0].src);
  assert.equal(frame.pathname + frame.search, '/new?tab=1');
  assert.match(frame.hash, /^#astrion-frame=/);
  assert.equal(view.frames[0].hidden, false);
  assert.equal(view.notice.hidden, true);
  assert.equal(view.timers.size, 0);
});

test('a redirect loop terminates without installing HTML from a redirect', async () => {
  const view = await runViewer(() => [302, '/login']);
  assert.equal(view.paths.length, 13);
  assert.equal(view.frames.length, 0);
  assert.match(view.status.textContent, /重定向次数过多/);
});

test('a failed Host status is shown even when the transport returned HTTP 200', async () => {
  const view = await runViewer(() => [503]);
  assert.equal(view.frames.length, 0);
  assert.match(view.status.textContent, /HTTP 503/);
});

test('the viewer keeps the loading notice until the Host has mounted', async () => {
  const view = await runViewer(() => [200]);
  const notify = view.connectFrame();
  assert.equal(view.notice.hidden, false);
  assert.equal(view.frames[0].hidden, true);
  assert.equal(view.status.textContent, '正在载入电脑界面…');
  notify({ type: 'mounted' });
  assert.equal(view.notice.hidden, true);
  assert.equal(view.frames[0].hidden, false);
  assert.equal(view.timers.size, 0);
});

test('a failed startup shows the reason and a late mount cannot clear it', async () => {
  const view = await runViewer(() => [200]);
  const notify = view.connectFrame();
  notify({ type: 'failed', message: '电脑页面样式加载失败（main.css）。' });
  notify({ type: 'mounted' });
  assert.equal(view.notice.hidden, false);
  assert.match(view.status.textContent, /样式加载失败（main\.css）/);
  assert.equal(view.frames[0].removed, true);
});

test('an unresponsive Host app shows a startup timeout after the handshake', async () => {
  const view = await runViewer(() => [200]);
  view.connectFrame();
  assert.equal(view.timers.size, 1);
  for (const onTimeout of view.timers.values()) onTimeout();
  assert.equal(view.notice.hidden, false);
  assert.match(view.status.textContent, /等待电脑界面启动超时/);
  assert.equal(view.frames[0].removed, true);
});
