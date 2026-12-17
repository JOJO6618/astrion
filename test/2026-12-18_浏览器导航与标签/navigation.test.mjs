// node --experimental-vm-modules --test test/2026-12-18_浏览器导航与标签/navigation.test.mjs
import assert from 'node:assert/strict';
import test from 'node:test';
import { setImmediate as tick } from 'node:timers/promises';
import { load } from '../2026-11-13_WindowsElectron/loader.mjs';
import { externalProtocolURL, manualNavigationURL, navigationURL } from '../../desktop-electron/src/browser/policy.js';

const { NativeBrowser } = await load('browser/index.js');
const { BrowserTabs } = await load('browser/tabs.js');
const address = input => manualNavigationURL(input, 'bing_cn');
const target = 'https://example.com/doc?q=1#intro';

function fixture(url = 'https://other.test/') {
  const calls = [];
  const profile = { key: 'local', searchEngine: () => 'google' };
  const browser = Object.assign(Object.create(NativeBrowser.prototype), {
    origin: 'http://localhost:8091', tabs: new Map(), selected: new Map([['one', 'first']]),
    features: new Map(), retention: { visit() {}, resume(tab) { if (tab.suspended) calls.push(['resume', tab.id]); } },
    registry: {
      persist() {}, clearDownloadAttribution() {},
      create(url, opts) { calls.push(['new', opts.owner, url]); },
      load(tab, value) { calls.push(['navigate', tab.id, value]); }
    },
    snapshot(host) { return { active: host.active()?.id }; }, layout() {}
  });
  const host = { owner: 'one', profile, lease: 'lease', presented: true, window: { isFocused: () => true },
    active: () => browser.tabs.get(browser.selected.get('one')) };
  const add = (id, url, options = {}) => browser.tabs.set(id, { id, url, owner: 'one', profile,
    view: { webContents: { isDestroyed: () => false } }, ...options });
  add('first', url);
  const open = (value = target) => browser.command(host, { action: 'conversation-link', value });
  return { browser, host, add, calls, open };
}

test('preserve existing pages, reuse current blank, keep address bar navigation in place', async () => {
  const { browser, host, calls, open } = fixture();
  await open();
  assert.deepEqual(calls.pop(), ['new', 'one', target]);
  await browser.command(host, { action: 'navigate', value: target });
  assert.deepEqual(calls.pop(), ['navigate', 'first', target]);
  host.active().url = 'about:blank';
  await open();
  assert.deepEqual(calls.pop(), ['navigate', 'first', target]);
  host.active().pendingURL = 'https://other.test/';
  await open();
  assert.deepEqual(calls.pop(), ['new', 'one', target]);
});

test('prefer exact existing or pending page to an empty tab, including query and fragment', async () => {
  const { host, add, calls, open } = fixture('about:blank');
  add('different-fragment', target + '2');
  add('other-query', target.replace('1', '2'));
  add('pending', 'about:blank', { pendingURL: target });
  assert.equal((await open(target.replace('example.com', 'EXAMPLE.COM:443'))).active, 'pending');
  Object.assign(host.active(), { pendingURL: '', url: target });
  assert.equal((await open()).active, 'pending');
  assert.deepEqual(calls, []);
  await open(target + '3');
  assert.deepEqual(calls, [['new', 'one', target + '3']]);
});

test('never reuse another owner, profile, closed page or internal page, resume the matching suspended tab', async () => {
  const { add, calls, open } = fixture();
  add('other', target, { owner: 'two' });
  add('wrong-profile', target, { profile: {} });
  add('internal', target, { section: 'downloads' });
  add('dead', target, { view: { webContents: { isDestroyed: () => true } } });
  await open();
  assert.deepEqual(calls.pop(), ['new', 'one', target]);
  add('sleeping', target, { suspended: true, view: null });
  assert.equal((await open()).active, 'sleeping');
  assert.deepEqual(calls, [['resume', 'sleeping']]);
});

test('conversation links accept only external HTTP(S) and never search or launch apps', async () => {
  const { open, calls } = fixture();
  for (const url of ['mailto:a@b.test', 'file:///tmp/x', 'https://name@example.org', 'http://localhost:8091/settings', 'words']) {
    await assert.rejects(open(url), /unsupported_browser_url/);
  }
  assert.deepEqual(calls, []);
});

test('distinguish domain names, private hosts, IP literals, search filters and search text', () => {
  for (const [input, expected] of [
    ['192.168.1.1', 'http://192.168.1.1/'], ['10.0.0.2:8080/a', 'http://10.0.0.2:8080/a'],
    ['172.31.0.3', 'http://172.31.0.3/'], ['https://192.168.1.1/page', 'https://192.168.1.1/page'],
    ['8.8.8.8', 'https://8.8.8.8/'], ['[fd00::2]:9000', 'http://[fd00::2]:9000/'],
    ['[::1]:5173', 'http://[::1]:5173/'], ['localhost:3000', 'http://localhost:3000/'],
    ['intranet:8000/app', 'http://intranet:8000/app'], ['router.local/a', 'http://router.local/a'],
    ['//example.com/a?b=1#x', 'https://example.com/a?b=1#x'], ['例子.测试/网页', new URL('https://例子.测试/网页').href],
    ['assets.awwwards.com/test.mp4', 'https://assets.awwwards.com/test.mp4'], ['localhost.example.com', 'https://localhost.example.com/']
  ]) assert.equal(address(input), expected, input);
  for (const input of ['rust 教程', '1234', 'site:example.org terms']) {
    assert.equal(address(input), `https://cn.bing.com/search?q=${encodeURIComponent(input)}`);
  }
  assert.equal(address('about:blank'), 'about:blank');
  assert.equal(address('file:///tmp/test.mp4'), 'file:///tmp/test.mp4');
  assert.throws(() => address('file://server/share/a'));
  assert.throws(() => navigationURL('file:///tmp/test.mp4'));
});

test('never forward custom schemes, credentials or malformed addresses to a search engine', () => {
  for (const input of ['data:text/plain,abc', 'javascript:123', 'blob:https://example.org/key', 'ftp://example.org',
    'tel:1234', 'magnet:?xt=urn:btih:abc', 'mailto:test@example.org', 'custom://send', 'ws://example.org',
    '[::1]:99999/path', '192.168.1.1:bad/private', '192.168.1.999/private',
    'https://user:password@example.org', '//user:password@example.org', 'http://', '127.0.0.1:99999', 'https://x/\nfoo']) {
    assert.throws(() => address(input), /(?:invalid|unsupported)_browser_url/, input);
  }
});

test('external app dispatch is allowlisted and bound to foreground lease and active tab', async () => {
  for (const input of ['mailto:test@example.org', 'tel:+12345', 'magnet:?xt=urn:btih:abc', 'ftp://example.org/file']) {
    assert.equal(externalProtocolURL(input), input);
  }
  for (const input of ['https://example.org', 'file:///tmp/test', 'javascript:alert(1)', 'ftp://user@example.org',
    'mailto:a@b.test?Attach=secret', 'mailto:a@b.test?subject=x%0d%0aX=y', 'tel:hello', 'magnet:?title=x']) {
    assert.throws(() => externalProtocolURL(input));
  }
  const { browser, host } = fixture();
  const payload = { action: 'open-protocol', lease: host.lease, id: 'first', value: 'mailto:test@example.org' };
  await assert.rejects(browser.command(host, { ...payload, lease: 'old' }), /stale_browser_view/);
  await assert.rejects(browser.command(host, { ...payload, id: 'old' }), /stale_browser_view/);
  await assert.rejects(browser.command(host, { ...payload, value: 'data:text/plain,abc' }), /unsupported_browser_url/);
  await browser.command(host, payload); // Mocked shell only.
  host.presented = false;
  await assert.rejects(browser.command(host, payload), /stale_browser_view/);
});

test('generic load rejection is retained without a matching committed media document', async () => {
  const registry = new BrowserTabs({ layout() {}, publish() {} });
  registry.persist = () => {};
  const tab = { profile: { searchEngine: () => 'google' }, view: { webContents: {
    getURL: () => target, isDestroyed: () => false, executeJavaScriptInIsolatedWorld: async () => false,
    loadURL: async () => { throw Object.assign(new Error('real error'), { code: 'ERR_FAILED', errno: -2 }); }
  } } };
  registry.load(tab, target);
  await tick(); assert.equal(tab.error, 'real error');
  registry.load(tab, target);
  tab.loadRequest.committedURL = target; tab.pendingURL = '';
  await tick(); assert.equal(tab.error, 'real error');
  registry.load(tab, target);
  tab.loadRequest.committedURL = target; tab.pendingURL = ''; tab.error = 'explicit did-fail-load';
  await tick(); assert.equal(tab.error, 'explicit did-fail-load');
  let finish;
  tab.view.webContents.executeJavaScriptInIsolatedWorld = () => new Promise(resolve => { finish = resolve; });
  registry.load(tab, target);
  tab.loadRequest.committedURL = target; tab.pendingURL = '';
  await tick();
  tab.view.webContents.loadURL = async () => {};
  registry.load(tab, 'https://second.example/');
  finish(false); await tick();
  assert.equal(tab.error, ''); assert.equal(tab.pendingURL, 'https://second.example/');
});
