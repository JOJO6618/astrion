// After npm run build, run with desktop-electron/node_modules/.bin/electron.
// Exercise the built Vue browser entry with the real preload and NativeBrowser IPC.
import { app, BaseWindow, ipcMain, WebContentsView } from 'electron';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';
import { NativeBrowser, setBrowserDataRoot } from '../../desktop-electron/src/browser/index.js';

const repo = fileURLToPath(new URL('../../', import.meta.url));
const root = mkdtempSync(join(tmpdir(), 'astrion-panel-'));
for (const name of ['userData', 'sessionData', 'downloads']) app.setPath(name, root);
setBrowserDataRoot(root);
const manifest = JSON.parse(readFileSync(join(repo, 'static/dist/.vite/manifest.json'), 'utf8'));
const entry = 'static/src/browserWindow.ts';
const styles = new Set(), seen = new Set();
function collect(key) {
  if (seen.has(key)) return;
  seen.add(key);
  for (const imported of manifest[key].imports || []) collect(imported);
  for (const file of manifest[key].css || []) styles.add(file);
}
collect(entry);
const server = createServer((req, res) => {
  const path = new URL(req.url, 'http://localhost').pathname;
  if (path === '/new') {
    res.setHeader('Content-Type', 'text/html; charset=utf-8');
    const links = [...styles].map(file => `<link rel="stylesheet" href="/static/dist/${file}">`).join('');
    return res.end(`<!doctype html>${links}<div id="browser-window-app"></div><script type="module" src="/static/dist/${manifest[entry].file}"></script>`);
  }
  if (/^\/static\/dist\/assets\/[\w.-]+\.(?:js|css)$/.test(path)) {
    res.setHeader('Content-Type', path.endsWith('js') ? 'text/javascript' : 'text/css');
    return res.end(readFileSync(join(repo, path)));
  }
  res.setHeader('Content-Type', 'application/json');
  if (path === '/api/session-status') return res.end(JSON.stringify({ success: true, session: { logged_in: true, username: 'fixture' } }));
  res.end(JSON.stringify({ success: false, tabs: [] }));
});
const pages = createServer((req, res) => {
  if (req.url === '/attachment') {
    res.writeHead(200, { 'Content-Type': 'application/octet-stream', 'Content-Disposition': 'attachment; filename="fixture.txt"' });
    return res.end('attachment');
  }
  res.writeHead(200, { 'Content-Type': 'text/html' });
  res.end('<!doctype html><title>Example page</title><input id="draft">');
});
async function start(site) {
  await new Promise(resolve => site.listen(0, '127.0.0.1', resolve));
  return `http://127.0.0.1:${site.address().port}`;
}
async function until(predicate, label) {
  const end = Date.now() + 8000;
  do { if (await predicate()) return; await delay(25); } while (Date.now() < end);
  throw new Error(`Timeout: ${label}`);
}
async function check() {
  await app.whenReady();
  const origin = await start(server), site = await start(pages);
  ipcMain.on('shell:theme-get', event => { event.returnValue = 'dark'; });
  const win = new BaseWindow({ show: false, width: 1050, height: 700 });
  // macOS does not schedule transition frames for a fully hidden window.
  win.setIgnoreMouseEvents(true);
  win.setOpacity(0.01);
  win.showInactive();
  const view = new WebContentsView({ webPreferences: { preload: join(repo, 'desktop-electron/src/preload-view.cjs'), sandbox: true, contextIsolation: true } });
  win.contentView.addChildView(view);
  view.setBounds({ x: 0, y: 0, width: 1050, height: 700 });
  const browser = new NativeBrowser(win, origin);
  const host = browser.addViewHost(view);
  const wc = view.webContents;
  const run = js => wc.executeJavaScript(js);
  const store = `document.querySelector('#browser-window-app').__vue_app__.config.globalProperties.$pinia._s.get('nativeBrowser')`;
  const open = url => run(`${store}.command('conversation-link', ${JSON.stringify(url)})`);
  const submit = (url, form = '.nb-address') => run(`(() => {
    const form = document.querySelector('${form}'); const field = form.querySelector('input');
    field.value = ${JSON.stringify(url)}; field.dispatchEvent(new Event('input',{bubbles:true})); form.requestSubmit();
  })()`);
  const visible = selector => run(`!!document.querySelector(${JSON.stringify(selector)})`);
  const settled = url => host.active()?.url === url && !host.active().pendingURL && !host.active().loadRequest && !host.active().error;
  wc.on('preload-error', (_, path, error) => console.error(path, error.message));
  wc.on('console-message', event => { if (event.level === 'error') console.error(event.message.slice(0, 260)); });
  try {
    await wc.loadURL(`${origin}/new?mode=agent&workspace=fixture&conversation=fixture`);
    await until(() => visible('.nb-newtab-search'), 'initial tab');
    const first = host.active();
    await submit('mailto:example@example.org', '.nb-newtab-search');
    await until(() => visible('.ui-dialog'), 'external confirmation');
    await run(`document.querySelector('.ui-dialog-actions button').click()`);
    assert.equal(await run(`${store}.externalAddress`), '');
    await until(async () => !await visible('html.ui-dialog-open'), 'cancel');
    await until(async () => !await visible('.ui-dialog'), 'dialog transition');
    assert.equal(host.active(), first);
    await submit('data:text/plain,private');
    await until(() => visible('.nb-error'), 'blocked scheme');
    assert.equal(first.url, 'about:blank');
    const a = `${site}/a`, b = `${site}/b`, c = `${site}/c`;
    await open(a); await until(() => settled(a), 'reuse blank');
    assert.equal(host.active(), first);
    await first.view.webContents.executeJavaScript(`document.querySelector('#draft').value = 'kept'`);
    await open(b); await until(() => settled(b), 'new tab');
    assert.equal(browser.tabs.size, 2);
    await open(a); await until(() => settled(a), 'switch');
    assert.equal(host.active(), first);
    assert.equal(await first.view.webContents.executeJavaScript(`document.querySelector('#draft').value`), 'kept');
    await submit(c.slice('http://'.length)); await until(() => settled(c), 'bare IP and port');
    assert.equal(host.active(), first);
    assert.equal(browser.tabs.size, 2);
    await open(`${site}/attachment`);
    await until(() => browser.tabs.size === 2 && host.profile.data.downloads.some(row => row.state === 'completed'), 'attachment');
    assert.equal(host.active(), first);
    assert.equal(await run(`document.querySelectorAll('.nb-tab').length`), 2);
    console.log('PASS: built Vue / IPC, cancel external app, block data, reuse blank, open new, keep draft, same-tab address, download and return');
  } catch (error) {
    console.error(await run(`JSON.stringify([document.visibilityState,document.querySelector('.ui-dialog-scrim')?.className,document.querySelector('.nb-error')?.innerText])`));
    throw error;
  } finally {
    browser.dispose(); wc.close(); win.destroy();
  }
}
check().then(() => app.exit(0), error => { console.error(error); app.exit(1); });
