import test from 'node:test';
import assert from 'node:assert/strict';
import { changePolicy, readPolicy, siteOrigin, DEFAULTS } from '../../desktop-electron/src/browser/site-policy.js';
import { SitePermissions } from '../../desktop-electron/src/browser/site-permissions.js';

const origin = 'https://example.org';
function fixture(saved) {
  const session = {
    setPermissionCheckHandler(fn) { this.check = fn; },
    setPermissionRequestHandler(fn) { this.request = fn; }
  };
  const profile = { session, data: { sitePolicy: saved }, flush() {} };
  const tabs = new Map();
  const add = (id, url = origin, remote = false) => {
    const wc = { url, getURL() { return this.url; }, isDestroyed: () => false,
      isAudioMuted() { return this.muted; }, setAudioMuted(value) { this.muted = value; } };
    const tab = { id, owner: 'one', profile, remote, view: { webContents: wc } };
    tabs.set(id, tab);
    return tab;
  };
  const tab = add('a');
  const host = { active: () => tab, lease: 'current', owner: 'one', window: { isFocused: () => true }, visible: true, presented: true };
  const manager = { tabs, hostFor: owner => owner === host.owner ? host : undefined,
    byContents: wc => [...tabs.values()].find(t => t.view.webContents === wc), publish() {}, send() {} };
  const sites = new SitePermissions(manager, profile);
  const wc = tab.view.webContents;
  const results = [];
  const request = (key, details = {}) => session.request(wc, key, answer => results.push(answer), details);
  const resolve = decision => sites.resolve(host, sites.snapshot(tab.owner)[0].id, decision);
  const set = (key, value, site = origin) => sites.update([{ origin: site, key, value }]);
  return { add, host, tab, wc, session, request, results, sites, set, resolve, profile };
}

test('only sound and unsolicited pop-ups default off, fullscreen on, others ask; allow is available globally', () => {
  assert.equal(Object.keys(DEFAULTS).length, 10);
  for (const [key, value] of Object.entries(DEFAULTS)) {
    assert.equal(value, ['sound', 'popups'].includes(key) ? 'block' : key === 'fullscreen' ? 'allow' : 'ask');
    assert.equal(changePolicy(readPolicy(), { key, value: 'allow', origin: null }).defaults[key], 'allow');
  }
});

test('precise origin and separate file identities, invalid changes rejected', () => {
  assert.equal(siteOrigin('https://EXAMPLE.org:443/foo?q=1'), origin);
  assert.equal(siteOrigin('file:///tmp/a.html?q=1#x'), 'file:///tmp/a.html');
  for (const bad of ['null', 'about:blank', 'data:text/html,test', 'https://example.org/path', '']) {
    assert.throws(() => changePolicy(readPolicy(), { key: 'sound', value: 'allow', origin: bad }));
  }
  for (const key of ['__proto__', 'cameraX', 'display-capture', 'sound']) {
    assert.throws(() => changePolicy(readPolicy(), { key, value: 'ask', origin }));
  }
  assert.deepEqual(readPolicy({ defaults: { sound: 'ask' }, sites: { null: { sound: 'allow' } } }), readPolicy());
});

test('speaker is persistent, profile wide and scoped to scheme, hostname and port', () => {
  const { add, sites, host, tab, wc, set, profile } = fixture();
  const peer = add('peer', origin + '/video');
  peer.owner = 'another chat';
  const others = ['http://example.org', 'https://sub.example.org', origin + ':1234'].map(url => add(url, url));
  const remote = add('remote', origin, true);
  sites.editTab(host, tab, { origin, key: 'sound', value: 'allow' });
  assert.equal(wc.muted, false);
  assert.equal(peer.view.webContents.muted, false);
  for (const other of [...others, remote]) assert.equal(other.view.webContents.muted, true);
  const restored = fixture(JSON.parse(JSON.stringify(profile.data.sitePolicy)));
  assert.equal(restored.sites.rule(origin, 'sound'), 'allow');
  set('sound', 'allow', null);
  assert.equal(remote.view.webContents.muted, true);
  set('sound', 'block');
  assert.equal(wc.muted, true);
  set('sound', 'inherit');
  assert.equal(wc.muted, false);
  assert.deepEqual(sites.policy.sites, {});
  set('*', 'reset', null);
  assert.equal(wc.muted, true);
});

test('media keys are isolated and only unresolved devices are prompted', () => {
  const { request, session, wc, sites, resolve, results } = fixture();
  request('media', { mediaTypes: ['audio'] });
  resolve('always');
  assert.equal(session.check(wc, 'media', origin + '/', { mediaType: 'audio' }), true);
  assert.equal(session.check(wc, 'media', origin, { mediaType: 'video' }), false);
  request('media', { mediaTypes: ['audio', 'video'] });
  assert.deepEqual(sites.snapshot('one')[0].permissions, ['camera']);
  resolve('block');
  request('media', { mediaTypes: ['video'] });
  request('media', { mediaTypes: ['audio'] });
  request('media', {});
  request('display-capture');
  request('media', { mediaTypes: ['audio'], requestingUrl: 'https://outside.org/' });
  assert.deepEqual(results, [true, false, false, true, false, false, false]);
});

test('one-shot decisions never persist, stale requests and concurrent policy edits fail closed', () => {
  const { request, resolve, results, sites, tab, host, wc, set } = fixture();
  request('geolocation'); resolve('once');
  request('geolocation'); resolve('deny');
  request('geolocation');
  assert.throws(() => sites.resolve({ ...host, owner: 'other' }, sites.snapshot('one')[0].id, 'always'));
  tab.pendingURL = origin + '/next'; sites.denyStale(); tab.pendingURL = '';
  request('geolocation'); set('geolocation', 'allow', null);
  request('geolocation');
  request('notifications'); wc.url = 'https://outside.org'; sites.denyStale();
  assert.throws(() => sites.editTab(host, tab, { origin, key: 'sound', value: 'allow' }));
  assert.deepEqual(sites.policy.sites, {});
  assert.deepEqual(results, [true, false, false, false, true, false]);
});

test('pointer lock requires active foreground and recent human interaction, including global allow', () => {
  const { request, tab, host, set, results } = fixture();
  set('pointerLock', 'allow', null);
  request('pointerLock'); tab.gestureUntil = Date.now() + 1000;
  request('pointerLock'); tab.automating = true; request('pointerLock');
  tab.automating = false; host.presented = false; request('pointerLock');
  assert.deepEqual(results, [false, true, false, false]);
});

test('automatic popup exceptions and multi-download prompts do not grant AI authority', () => {
  const { sites, tab, set, resolve, profile } = fixture();
  assert.equal(sites.popupAllowed(tab), false);
  tab.popupUntil = Date.now() + 1000;
  assert.equal(sites.popupAllowed(tab), true);
  assert.equal(sites.popupAllowed(tab), false);
  set('popups', 'allow');
  assert.equal(sites.popupAllowed(tab), true);
  let allowed;
  sites.request(tab, ['multipleDownloads'], result => { allowed = result; });
  assert.equal(allowed, undefined);
  resolve('always'); assert.equal(allowed, true);
  assert.deepEqual(Object.keys(profile.data), ['sitePolicy']);
  set('*', 'reset'); assert.deepEqual(sites.policy.sites, {});
});

test('disk failure leaves policy unchanged and does not grant pending access', () => {
  const { request, profile, resolve, results, sites } = fixture();
  profile.flush = () => { throw new Error('write failed'); };
  request('clipboard-read');
  assert.throws(() => resolve('always'), /write failed/);
  assert.deepEqual(results, [false]);
  assert.deepEqual(sites.policy, readPolicy());
});

test('concurrent files consume a single grant individually or a persistent grant together', () => {
  const { sites, tab, resolve, results } = fixture();
  const queue = () => sites.request(tab, ['multipleDownloads'], value => results.push(value));
  queue(); queue(); queue();
  resolve('once');
  assert.deepEqual(results, [true]);
  assert.equal(sites.pending.size, 2);
  resolve('always');
  assert.deepEqual(results, [true, true, true]);
  assert.equal(sites.pending.size, 0);
});

test('opaque subframes cannot silently inherit the main frame grant', () => {
  const { request, set, results } = fixture();
  set('geolocation', 'allow');
  request('geolocation', { isMainFrame: false, requestingUrl: '' });
  request('geolocation', { isMainFrame: false, requestingUrl: 'https://other.org/path' });
  assert.deepEqual(results, [false, false]);
});
