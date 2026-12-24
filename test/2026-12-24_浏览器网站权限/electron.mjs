// Run with Electron after npm run build. Local fixtures only, no live user profile.
import { app, BaseWindow, ipcMain, WebContentsView } from 'electron';
import { readFileSync, readdirSync, mkdtempSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createServer } from 'node:http';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';
import assert from 'node:assert/strict';
import { NativeBrowser, setBrowserDataRoot } from '../../desktop-electron/src/browser/index.js';
import { BrowserProfile } from '../../desktop-electron/src/browser/profile.js';
import { openManagement, checkPopout, checkResets } from './panel-fixture.mjs';

const root = mkdtempSync(join(tmpdir(), 'astrion-permissions-'));
for (const name of ['userData', 'sessionData', 'downloads']) app.setPath(name, root);
setBrowserDataRoot(root);
const repo = fileURLToPath(new URL('../../', import.meta.url));
const manifest = JSON.parse(readFileSync(join(repo, 'static/dist/.vite/manifest.json')));
const styles = new Set(), visited = new Set();
function collect(key) {
  if (visited.has(key)) return;
  visited.add(key);
  for (const dep of manifest[key].imports || []) collect(dep);
  for (const css of manifest[key].css || []) styles.add(css);
}
collect('static/src/browserWindow.ts');
const links = [...styles].map(css => `<link rel="stylesheet" href="/static/dist/${css}">`).join('');
async function serve(handler) {
  const server = createServer(handler);
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  return `http://127.0.0.1:${server.address().port}`;
}
async function wait(predicate, label) {
  for (let n = 0; n < 160; n++) {
    if (await predicate()) return;
    await delay(40);
  }
  throw new Error('Timeout: ' + label);
}
async function run() {
  await app.whenReady();
  const origin = await serve((req, res) => {
    const path = req.url.split('?')[0];
    if (path === '/new' || path === '/browser-window') {
      res.setHeader('Content-Type', 'text/html; charset=utf-8');
      return res.end(`<!doctype html>${links}<div id="browser-window-app"></div><script type="module" src="/static/dist/${manifest['static/src/browserWindow.ts'].file}"></script>`);
    }
    if (/^\/static\/dist\/assets\/[\w.-]+\.(js|css)$/.test(path)) {
      res.setHeader('Content-Type', path.endsWith('css') ? 'text/css' : 'text/javascript');
      return res.end(readFileSync(join(repo, path)));
    }

    res.setHeader('Content-Type', 'application/json');
    res.end(JSON.stringify({ success: path === '/api/session-status', session: { logged_in: true, username: 'fixture' } }));
  });
  const page = (req, res) => {
    if (req.url === '/file') {
      res.writeHead(200, { 'Content-Disposition': 'attachment; filename="sample.txt"', 'Content-Type': 'application/octet-stream' });
      return res.end('test');
    }
    res.setHeader('Content-Type', 'text/html');
    res.end('<title>Fixture</title><body>Fixture</body>');
  };
  const site = await serve(page), other = await serve(page);
  ipcMain.on('shell:theme-get', e => { e.returnValue = 'dark'; });
  const win = new BaseWindow({ show: false, width: 900, height: 700 });
  win.setIgnoreMouseEvents(true);
  win.setOpacity(0.01);
  win.showInactive();
  const browser = new NativeBrowser(win, origin);
  const view = () => new WebContentsView({ webPreferences: { preload: join(repo, 'desktop-electron/src/preload-view.cjs'), sandbox: true, contextIsolation: true } });
  const panel = view();
  win.contentView.addChildView(panel);
  panel.setBounds({ x: 0, y: 0, width: 900, height: 700 });
  const host = browser.addViewHost(panel);
  const evalPanel = js => panel.webContents.executeJavaScript(js);
  const errors = [];
  panel.webContents.on('console-message', e => { if (e.level === 'error') errors.push(e.message.slice(0, 180)); });
  try {
    await panel.webContents.loadURL(origin + '/new?mode=agent&workspace=fixture&conversation=fixture');
    await wait(() => evalPanel(`!!document.querySelector('.nb-newtab-search')`), 'host');
    assert.equal(await evalPanel('typeof astrionBrowser.siteSettings'), 'undefined');
    host.window.isFocused = () => true;
    const tab = host.active(), wc = tab.view.webContents;
    const sites = browser.profileFeatures(tab.profile).sites;
    const configure = patch => { if (patch) sites.update([patch]); return sites.policy; };
    assert.equal(sites.policy.defaults.sound, 'block');
    const switchSound = await openManagement({ browser, host, run: evalPanel, wait });
    await checkPopout({ browser, host, repo, wait, switchSound });
    const closeInternal = async () => {
      const id = host.active().id;
      await wait(() => evalPanel(`!!document.querySelector('.nb-internal-header button')`), 'internal page');
      await evalPanel(`document.querySelector('.nb-internal-header button').click()`);
      await wait(() => host.active()?.id !== id, 'internal tab closed');
    };
    await closeInternal(); await closeInternal();
    assert.equal(host.active(), tab);
    assert.equal(browser.snapshot(host).siteSettings, undefined);
    await wc.loadURL(site);
    assert.equal(wc.isAudioMuted(), true);
    assert.equal(await wc.executeJavaScript('typeof window.astrionBrowser'), 'undefined');
    const peer = browser.registry.create(site + '/peer', { owner: tab.owner, profile: tab.profile, select: false });
    await wait(() => peer.committedDocument, 'peer');
    await configure({ origin: site, key: 'sound', value: 'allow' });
    assert.equal(wc.isAudioMuted(), false);
    assert.equal(peer.view.webContents.isAudioMuted(), false);
    await peer.view.webContents.loadURL(other);
    assert.equal(peer.view.webContents.isAudioMuted(), true);
    await wait(() => evalPanel(`!!document.querySelector('.nb-address .nb-button')`), 'toolbar');
    await evalPanel(`document.querySelector('.nb-address .nb-button').click()`);
    await wait(() => evalPanel(`document.querySelectorAll('.nb-site-info .ui-select-trigger').length === 10`), 'site controls');
    assert.equal(await evalPanel(`document.querySelector('.nb-site-trigger').getAttribute('aria-expanded')`), 'true');
    await wait(() => host.visible, 'panel visibility');
    await assert.rejects(browser.command(host, { action: 'site-rule', lease: host.lease, id: tab.id,
      value: { origin: null, key: 'sound', value: 'allow' } }), /stale_browser_view/);
    await evalPanel(`document.querySelector('.nb-site-info .ui-select-trigger').click()`);
    await wait(() => evalPanel(`document.querySelectorAll('[role=listbox] [role=option]').length === 3`), 'site dropdown');
    await evalPanel(`document.querySelectorAll('[role=listbox] [role=option]')[0].click()`);
    await wait(() => wc.isAudioMuted(), 'inherit default');
    assert.ok(!(await configure()).sites[site]);
    await evalPanel(`document.querySelector('.nb-address .nb-button').click()`);
    // Simulate the Chromium notification. Verify native mute flags, not physical output.
    wc.emit('audio-state-changed', { audible: true });
    await wait(() => evalPanel(`!!document.querySelector('.nb-tab-sound')`), 'muted indicator');
    await evalPanel(`document.querySelector('.nb-tab-sound').click()`);
    await wait(() => !wc.isAudioMuted(), 'unmute site');
    wc.emit('audio-state-changed', { audible: false });
    await wait(() => evalPanel(`!document.querySelector('.nb-tab-sound')`), 'silent tab');
    await configure({ origin: site, key: 'sound', value: 'allow' });
    wc.emit('audio-state-changed', { audible: true });
    await wait(() => evalPanel(`!!document.querySelector('.nb-tab-sound')`), 'speaker');
    await evalPanel(`document.querySelector('.nb-tab-sound').click()`);
    await wait(() => wc.isAudioMuted(), 'speaker mutes');
    assert.equal((await configure()).sites[site].sound, 'block');
    assert.equal(JSON.parse(readFileSync(tab.profile.file)).sitePolicy.sites[site].sound, 'block');
    assert.equal(await wc.executeJavaScript(`window.open('${other}') === null`), true);
    // The test window stays inactive and the page never captures the host pointer.
    wc.sendInputEvent({ type: 'mouseDown', x: 9, y: 9, button: 'left', clickCount: 1 });
    wc.sendInputEvent({ type: 'mouseUp', x: 9, y: 9, button: 'left', clickCount: 1 });
    await wait(() => sites.canLock(tab), 'native gesture');
    await wc.executeJavaScript(`document.body.innerHTML = '<button onclick="window.testClick = true">Verify input</button>'`);
    const identity = { username: 'fixture', workspace_id: 'fixture', conversation_id: 'fixture' };
    const call = (op, args = {}) => browser.ai.call({
      call_id: `site-${op}`, op, identity, any_site: true,
      args: { tab_id: browser.ai.shortId(tab.owner, tab), ...args }
    });
    const { snapshot } = await call('snapshot');
    const target = snapshot.text.split('\n').find(line => line.includes('Verify input'))?.match(/\[ref=(e\d+)\]/)?.[1];
    assert.ok(target, snapshot.text);
    const click = await call('click', { target });
    assert.equal(click.success, true);
    assert.equal(await wc.executeJavaScript('window.testClick'), true);
    assert.equal(sites.canLock(tab), false);
    assert.equal(tab.aiSendingInput, false);
    assert.equal(tab.automating, false);
    // Exercise Chromium's media permission request but decline before accessing hardware.
    await wc.executeJavaScript(`void navigator.mediaDevices.getUserMedia({ audio: true, video: true }).catch(()=>{})`);
    await wait(() => sites.snapshot(host.owner).length, 'media permission');
    assert.deepEqual(sites.snapshot(host.owner)[0].permissions.sort(), ['camera', 'microphone']);
    await wait(() => evalPanel(`document.querySelectorAll('.nb-permission button').length === 4`), 'media controls');
    await evalPanel(`document.querySelectorAll('.nb-permission button')[2].click()`);
    await wait(() => !sites.pending.size, 'deny capture');
    assert.equal(sites.rule(site, 'microphone'), 'ask');
    await wc.executeJavaScript(`void navigator.geolocation.getCurrentPosition(()=>{},()=>{})`);
    await wait(() => sites.snapshot(host.owner).length, 'geolocation');
    await wait(() => evalPanel(`document.querySelectorAll('.nb-permission button').length === 4`), 'prompt');
    await evalPanel(`document.querySelectorAll('.nb-permission button')[3].click()`);
    await wait(() => sites.rule(site, 'geolocation') === 'block', 'block');
    const download = () => wc.executeJavaScript(`(() => { const a = document.createElement('a'); a.href='/file'; a.download='sample.txt'; a.click() })()`);
    await download();
    await wait(() => tab.profile.data.downloads[0]?.state === 'completed', 'first download');
    await download();
    await wait(() => sites.snapshot(host.owner).length, 'repeat download');
    await wait(() => evalPanel(`document.querySelectorAll('.nb-permission button').length === 4`), 'download prompt');
    await evalPanel(`document.querySelectorAll('.nb-permission button')[0].click()`);
    await wait(() => tab.profile.data.downloads.filter(row => row.state === 'completed').length === 2, 'approved download');
    assert.ok(existsSync(tab.profile.data.downloads[0].path));
    await download();
    await wait(() => sites.snapshot(host.owner).length, 'second prompt');
    await wait(() => evalPanel(`document.querySelectorAll('.nb-permission button').length === 4`), 'second download prompt');
    await evalPanel(`document.querySelectorAll('.nb-permission button')[2].click()`);
    await wait(() => tab.profile.data.downloads[0]?.state === 'cancelled', 'deny once');
    assert.equal(tab.profile.data.downloads[0].path, null);
    const files = readdirSync(join(root, 'Astrion')).sort();
    assert.deepEqual(files, ['sample (1).txt', 'sample.txt']);
    await evalPanel(`document.querySelector('.nb-site-trigger').click()`);
    await wait(() => evalPanel(`!!document.querySelector('.nb-manage-sites')`), 'manage shortcut');
    await evalPanel(`document.querySelector('.nb-manage-sites').click()`);
    await wait(() => evalPanel(`!!document.querySelector('.nb-site-settings .ui-switch')`), 'shortcut destination');
    await switchSound('allow');
    assert.equal(wc.isAudioMuted(), true);
    assert.equal(peer.view.webContents.isAudioMuted(), false);
    const restored = new BrowserProfile(root, 'fixture');
    assert.equal(restored.data.sitePolicy.sites[site].geolocation, 'block');
    assert.equal(restored.data.sitePolicy.defaults.sound, 'allow');
    await checkResets({ run: evalPanel, wait, sites, site, wc, peer });
    await closeInternal();
    await wait(() => host.active() === tab && host.visible, 'returned to website');
    await wc.loadURL(site + '/before');
    await wc.executeJavaScript(`void navigator.geolocation.getCurrentPosition(()=>{},()=>{})`);
    await wait(() => sites.pending.size > 0, 'pending before navigation');
    const pending = sites.snapshot(host.owner)[0];
    await wc.loadURL(other + '/after');
    assert.equal(sites.pending.size, 0);
    assert.throws(() => sites.resolve(host, pending.id, 'always'), /stale_browser_view/);
    assert.equal(sites.rule(site, 'geolocation'), 'ask');
    await wc.loadURL(site + '/popups');
    await configure({ origin: site, key: 'popups', value: 'allow' });
    await wc.executeJavaScript(`void window.open('${other}/popup')`);
    await wait(() => browser.tabs.size === 3 && host.active()?.committedDocument, 'allowed popup');
    assert.ok(host.active().view.webContents.isAudioMuted());
    await configure({ origin: null, key: 'sound', value: 'allow' });
    const remote = browser.registry.create(site, { owner: 'isolated-remote', profile: tab.profile, remote: true });
    await wait(() => remote.committedDocument, 'remote navigation');
    assert.equal(remote.view.webContents.isAudioMuted(), true);
    assert.equal(wc.isAudioMuted(), false);
    assert.deepEqual(errors, []);
    console.log('PASS Electron profile reload, settings controls, site reset, trusted IPC, panel, mute flags, remote mute, navigation, popup rules, media and geolocation denial, approved and denied downloads');
  } finally {
    browser.dispose();
    if (!panel.webContents.isDestroyed()) panel.webContents.close();
    win.destroy();
  }
}
run().then(() => app.exit(0), error => { console.error(error); app.exit(1); });
