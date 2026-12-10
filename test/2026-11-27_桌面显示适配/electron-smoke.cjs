// Run with the desktop Electron executable after building the frontend.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const http = require('node:http');
const path = require('node:path');
const { setTimeout: delay } = require('node:timers/promises');
const { pathToFileURL } = require('node:url');
const { app, screen } = require('electron');

const root = path.resolve(__dirname, '../..');
const cache = path.join(root, 'cache');
fs.mkdirSync(cache, { recursive: true });
app.setPath('userData', fs.mkdtempSync(path.join(cache, 'display-smoke-profile-')));
const resultPath = path.join(cache, 'display-smoke-result.json');

const dist = path.join(root, 'static', 'dist');
const manifest = JSON.parse(fs.readFileSync(path.join(dist, '.vite', 'manifest.json'), 'utf8'));
const chrome = manifest['static/src/chrome.ts'];
const contentCss = manifest['static/src/main.ts'].css[0];
const contentHtml = `<!doctype html><html class="desktop-workspace"><title>Probe content</title>
<link rel="stylesheet" href="/static/dist/${contentCss}"><div id="app"></div></html>`;
const storageSeed = '<script>localStorage.setItem("agents_sidebar_collapsed", "0");</script>';
const chromeHtml = fs.readFileSync(path.join(root, 'static', 'chrome.html'), 'utf8')
  .replace('/static/dist/assets/chrome.css', `/static/dist/${chrome.css[0]}`)
  .replace('/static/dist/assets/chrome.js', `/static/dist/${chrome.file}`)
  .replace('<div id="chrome-app"></div>', `<div id="chrome-app"></div>${storageSeed}`);
const snapshot = { success: true, version: 3, revision: 1, active_key: 'tab_probe', tabs: [
  { key: 'tab_probe', kind: 'new', conversation_kind: 'chat', placement: 'main' }
] };
const apiResponses = new Map([
  ['/api/conversation-tabs', snapshot],
  ['/api/chat/conversations', { success: true, data: [] }],
  ['/api/host/workspaces', { success: true, data: { workspaces: [] } }],
  ['/api/personalization', { success: true, data: {} }],
  ['/api/tasks', { success: true, data: [] }]
]);
const requestedPaths = new Set();
const rendererErrors = [];
const server = http.createServer((request, response) => {
  const pathname = new URL(request.url, 'http://localhost').pathname;
  requestedPaths.add(pathname);
  if (pathname === '/chrome' || pathname === '/chat/new') {
    response.setHeader('Content-Type', 'text/html; charset=utf-8');
    return response.end(pathname === '/chrome' ? chromeHtml : contentHtml);
  }
  if (pathname === '/static/security.js' || /^\/static\/dist\/assets\/[\w.-]+$/.test(pathname)) {
    const file = path.join(root, pathname);
    if (fs.existsSync(file)) {
      response.setHeader('Content-Type', pathname.endsWith('.css') ? 'text/css' : 'text/javascript');
      return fs.createReadStream(file).pipe(response);
    }
  }
  response.setHeader('Content-Type', 'application/json');
  const payload = apiResponses.get(pathname);
  if (!payload) response.statusCode = 404;
  return response.end(JSON.stringify(payload || { success: false, error: 'Unimplemented smoke route' }));
});

async function until(label, condition) {
  const end = Date.now() + 8000;
  while (Date.now() < end) {
    const result = await condition();
    if (result) return result;
    await delay(40);
  }
  throw new Error(`Timed out: ${label}`);
}

function finish(result) {
  const diagnostics = result.ok ? {} : { requestedPaths: [...requestedPaths], rendererErrors };
  fs.writeFileSync(resultPath, JSON.stringify({ ...result, ...diagnostics }, null, 2));
  app.exit(result.ok ? 0 : 1);
}
setTimeout(() => finish({ ok: false, error: 'Smoke test timed out' }), 35000).unref();

app.whenReady().then(async () => {
  await new Promise((resolve, reject) => server.once('error', reject).listen(0, '127.0.0.1', resolve));
  const { createMainWindow } = await import(pathToFileURL(path.join(root, 'desktop-electron/src/window.js')).href);
  const window = createMainWindow(server.address().port);
  const { workArea, scaleFactor } = screen.getDisplayMatching(window.getBounds());
  const initial = window.getBounds();
  assert.ok(initial.x >= workArea.x && initial.y >= workArea.y);
  assert.ok(initial.x + initial.width <= workArea.x + workArea.width);
  assert.ok(initial.y + initial.height <= workArea.y + workArea.height);
  assert.ok(workArea.width >= 950, 'The smoke test needs at least 950 logical pixels of width');

  const chromeView = window.contentView.children[0];
  const renderer = chromeView.webContents;
  renderer.on('console-message', ({ level, message }) => {
    if (level === 'warning' || level === 'error') rendererErrors.push(message);
  });
  const sidebar = async (expected) => {
    let width;
    let bounds;
    try {
      return await until(`sidebar width ${expected}`, async () => {
        width = await renderer.executeJavaScript('document.querySelector(".conversation-sidebar")?.getBoundingClientRect().width');
        const content = window.contentView.children.find(view => view.webContents?.getURL().includes('/chat/new?'));
        bounds = content?.getBounds();
        return width === expected && bounds?.x === width && bounds;
      });
    } catch (error) {
      const chromeState = await renderer.executeJavaScript(`({
        width: innerWidth,
        devicePixelRatio,
        loaded: document.readyState,
        sidebarBridge: typeof window.astrionShell?.setSidebarWidth,
        root: document.querySelector('#chrome-app')?.innerHTML.slice(0, 500)
      })`);
      throw new Error(`${error.message}. Actual sidebar=${width}, content=${JSON.stringify(bounds)}, chrome=${renderer.getURL()}, state=${JSON.stringify(chromeState)}`);
    }
  };
  const evaluate = (script) => renderer.executeJavaScript(script);
  const toggle = () => evaluate('document.querySelector(".conversation-sidebar-toggle").click()');
  const panel = () => evaluate(`(() => {
    const element = document.querySelector('#desktop-conversation-panel');
    const { x, y, width, bottom } = element.getBoundingClientRect();
    return { x, y, width, bottom, viewportHeight: innerHeight, inert: element.inert,
      radius: getComputedStyle(element).borderRadius };
  })()`);
  const waitForOverlay = (raised) => until(`chrome overlay raised=${raised}`, () =>
    (window.contentView.children.at(-1) === chromeView) === raised);

  window.setBounds({ ...initial, x: workArea.x, width: 950 });
  const docked = await sidebar(320);
  const dockedPanel = await panel();
  assert.equal(dockedPanel.x, 44);
  assert.equal(dockedPanel.y, 46);
  assert.equal(dockedPanel.width, 276);
  const toolbar = await evaluate(`Array.from(document.querySelectorAll('.conversation-sidebar-controls button'),
    button => button.title || button.getAttribute('aria-label'))`);
  assert.equal(toolbar.length, 7);
  assert.ok(toolbar.every(Boolean));
  assert.equal(await evaluate('document.querySelectorAll("#desktop-conversation-panel .sidebar-nav-row").length'), 2);
  const content = window.contentView.children.find(view => view.webContents?.getURL().includes('/chat/new?'));
  assert.equal(await content.webContents.executeJavaScript('getComputedStyle(document.body).clipPath'), 'inset(0px round 16px 0px 0px 16px)');

  window.setSize(800, initial.height);
  await sidebar(44);
  await waitForOverlay(true);
  window.setSize(600, initial.height);
  const narrow = await sidebar(44);
  const floating = await until('floating panel in position', async () => {
    const bounds = await panel();
    return bounds.x === 48 && bounds;
  });
  assert.equal(narrow.width, window.getContentBounds().width - 44);
  assert.equal(narrow.y, docked.y);
  assert.equal(floating.y, narrow.y + 4);
  assert.equal(floating.bottom, floating.viewportHeight - 4);
  assert.equal(floating.radius, '12px');
  assert.equal(floating.inert, false);

  await evaluate('document.querySelector(".desktop-sidebar-dismiss-area").click()');
  await waitForOverlay(false);
  assert.equal((await panel()).inert, true);
  assert.equal(await evaluate('document.activeElement.classList.contains("conversation-sidebar-toggle")'), true);
  await toggle();
  await waitForOverlay(true);
  await sidebar(44);
  window.setSize(950, initial.height);
  await sidebar(320);
  await waitForOverlay(false);
  assert.equal((await panel()).inert, false);
  window.setSize(800, initial.height);
  await sidebar(44);
  await waitForOverlay(true);
  await evaluate('window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }))');
  await waitForOverlay(false);
  assert.equal((await panel()).inert, true);
  const devicePixelRatio = await renderer.executeJavaScript('devicePixelRatio');
  const forcedScale = app.commandLine.getSwitchValue('force-device-scale-factor');
  if (forcedScale) assert.ok(Math.abs(devicePixelRatio - Number(forcedScale)) < 0.001);
  window.destroy();
  finish({ ok: true, scaleFactor, devicePixelRatio, initial, workArea, docked, narrow, floating });
}).catch(error => finish({ ok: false, error: String(error.stack || error) }));
