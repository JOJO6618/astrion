// After npm run build: desktop-electron/node_modules/.bin/electron test/2026-12-16_桌面内容区圆角/electron.cjs
const { app, BaseWindow } = require('electron');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const { setTimeout: delay } = require('node:timers/promises');
const root = path.resolve(__dirname, '../..');
const cache = path.join(root, 'cache');
fs.mkdirSync(cache, { recursive: true });
app.setPath('userData', fs.mkdtempSync(path.join(cache, 'surface-smoke-')));
const dist = path.join(root, 'static/dist');
const manifest = JSON.parse(fs.readFileSync(path.join(dist, '.vite/manifest.json')));
const css = manifest['static/src/main.ts'].css.map(file => fs.readFileSync(path.join(dist, file), 'utf8')).join('\n');
// Use the production head and initial placeholder. Do not load Vue or connect to a Host.
const html = fs.readFileSync(path.join(root, 'static/index.html'), 'utf8').split('<script src=')[0] + '</body></html>';
let release;
const waiting = new Promise(resolve => { release = resolve; });
const server = http.createServer(async (req, res) => {
  const pathname = new URL(req.url, 'http://localhost').pathname;
  if (pathname === '/settings') await waiting;
  if (pathname === '/static/style.css') return res.writeHead(200, { 'Content-Type': 'text/css' }).end(css);
  if (pathname.startsWith('/static/')) return res.writeHead(204).end();
  res.writeHead(200, { 'Content-Type': 'text/html' }).end(pathname === '/chrome' ? '<!doctype html><title>Chrome</title>' : html);
});

async function until(check) {
  for (let i = 0; i < 250; i++) {
    const result = check();
    if (result) return result;
    await delay(20);
  }
  throw new Error(`Timed out: ${check}`);
}

async function run() {
  await new Promise((resolve, reject) => server.once('error', reject).listen(0, '127.0.0.1', resolve));
  const { createMainWindow } = await import('../../desktop-electron/src/window.js');
  const main = createMainWindow(server.address().port);
  const rootView = main.contentView;
  const [chrome, plate] = rootView.children;
  assert.ok(plate && !plate.webContents && plate.getVisible());
  const send = source => chrome.webContents.executeJavaScript(`window.astrionShell.${source}`);
  await until(() => chrome.webContents.getURL().endsWith('/chrome') && !chrome.webContents.isLoading());
  await send('setSidebarWidth(44)');
  await until(() => plate.getBounds().x === 44);
  const chat = { key: 'chat', kind: 'conv', workspace_id: 'w', conversation_id: 'conv_20261216_180707_851', placement: 'main' };
  const settings = { key: 'settings', kind: 'page', page_type: 'settings', route: '/settings' };
  let revision = 0;
  const open = active_key => send(`forwardTabsState(${JSON.stringify({ version: 3, revision: ++revision, tabs: [chat, settings], active_key })})`);
  const loaded = key => rootView.children.find(v => v.webContents?.getURL().includes(`tab=${key}`) && !v.webContents.isLoading());
  const checkHead = async (view, history) => {
    const state = await view.webContents.executeJavaScript(`({
      clip: getComputedStyle(document.body).clipPath,
      app: getComputedStyle(document.getElementById('app')).backgroundColor,
      placeholder: getComputedStyle(document.getElementById('initial-conversation-opening')).display !== 'none'
    })`);
    assert.deepEqual(state, { clip: 'inset(0px round 16px 0px 0px 16px)', app: 'rgba(0, 0, 0, 0)', placeholder: history });
  };
  await open('chat');
  const first = await until(() => loaded('chat'));
  await checkHead(first, true);
  await open('settings');
  await until(() => !first.getVisible() && rootView.children.length === 4);
  assert.equal(rootView.children[1], plate);
  assert.ok(plate.getVisible());
  assert.deepEqual(plate.getBounds(), { ...first.getBounds(), width: first.getBounds().width + 16 });
  await open('chat');
  await until(() => first.getVisible());
  release();
  const second = await until(() => loaded('settings'));
  assert.ok(!second.getVisible());
  await open('settings');
  await until(() => second.getVisible());
  await checkHead(second, false);
  await send('setChromeOverlay(true)');
  await until(() => rootView.children.at(-1) === chrome);
  await send('setSidebarWidth(320)');
  await until(() => plate.getBounds().x === 320);
  await send('setChromeOverlay(false)');
  await until(() => rootView.children[0] === chrome);
  assert.equal(rootView.children[1], plate);
  assert.equal(second.getBounds().x, 320);
  chat.placement = 'detached';
  await open('settings');
  await until(() => !rootView.children.includes(first));
  assert.ok(BaseWindow.getAllWindows().some(w => w !== main && w.contentView.children.includes(first)));
  assert.ok(rootView.children.includes(plate));
  chat.placement = 'main';
  await open('chat');
  await until(() => rootView.children.includes(first) && first.getVisible());
  assert.equal(rootView.children[1], plate);
  main.destroy();
  console.log('PASS native surface, delayed navigation, pre-Vue clipping, overlay order, detach and dock');
}

setTimeout(() => app.exit(2), 25000).unref();
app.whenReady().then(run).then(() => app.exit(0), err => { console.error(err); app.exit(1); });
