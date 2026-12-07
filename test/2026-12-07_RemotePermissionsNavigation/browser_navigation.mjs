import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { chromium } from '@playwright/test';
import ts from 'typescript';

const root = new URL('../../', import.meta.url);
const site = new URL('backend-rust/remote-relay/site/', root);
const mount = '/d/' + '1'.repeat(32) + '/';
let delay = 0;
const requests = [];
const facade = ts.transpileModule(await readFile(new URL('static/src/utils/browserLocation.ts', root), 'utf8'), {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ES2022 }
}).outputText;
const hostHtml = `<!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"></head><body><div id="app"></div><script type="module" src="/static/fixture.js"></script></body></html>`;
const hostScript = `import { browserLocation } from './location.js';
window.fixtureId = crypto.randomUUID();
window.fixtureLocation = browserLocation;
window.fixtureEvents = [];
window.addEventListener('popstate', e => { window.fixtureEvents.push(e.state); render(); });
function render() { document.getElementById('app').innerHTML = '<main><h1>' + browserLocation.pathname + '</h1><a id="settings" href="/settings/models?tab=2">设置</a><button id="push">创建对话</button><button id="replace">替换路径</button><button id="full">打开登录</button><button id="fail">错误页面</button><button id="hash">锚点</button><button id="refresh">刷新</button></main>'; }
render();
document.addEventListener('click', e => {
 if(e.target.id === 'push') { history.pushState({ conversation: 1 }, '', '/conv_test?workspace_id=w'); render(); }
 if(e.target.id === 'replace') { history.replaceState({ conversation: 2 }, '', '/conv_replaced'); render(); }
 if(e.target.id === 'full') browserLocation.assign('/login');
 if(e.target.id === 'fail') browserLocation.assign('/fail');
 if(e.target.id === 'hash') browserLocation.hash = 'anchor';
 if(e.target.id === 'refresh') browserLocation.reload();
});`;
const server = createServer(async (req, res) => {
  try {
    const url = new URL(req.url, 'http://localhost');
    if (url.pathname === mount + '.astrion/context') {
      res.setHeader('content-type', 'application/json'); res.end(JSON.stringify({ view: 'test', assets: mount + '.astrion/assets/test/' })); return;
    }
    if (url.pathname === mount + '.astrion/http') {
      const path = url.searchParams.get('path'); requests.push(path);
      if (delay) await new Promise(resolve => setTimeout(resolve, delay));
      res.setHeader('x-astrion-host-status', path === '/fail' ? '503' : '200');
      res.setHeader('x-astrion-application-page', '1');
      res.setHeader('content-type', 'text/html'); res.end(hostHtml); return;
    }
    if (url.pathname.startsWith(mount + '.astrion/assets/test/')) {
      res.setHeader('content-type', 'text/javascript'); res.setHeader('access-control-allow-origin', '*');
      res.end(url.pathname.endsWith('location.js') ? facade : hostScript); return;
    }
    if (url.pathname.startsWith('/assets/')) {
      const file = url.pathname.split('/').at(-1);
      if (!['view.js', 'frame.js', 'navigation.js', 'view.css'].includes(file)) { res.writeHead(404).end(); return; }
      res.setHeader('content-type', file.endsWith('css') ? 'text/css' : 'text/javascript');
      res.setHeader('access-control-allow-origin', '*'); res.end(await readFile(new URL(file, site))); return;
    }
    res.setHeader('content-type', 'text/html');
    if (req.headers['sec-fetch-dest'] === 'iframe') {
      const origin = `http://${req.headers.host}`;
      res.setHeader('content-security-policy', `sandbox allow-scripts allow-forms allow-downloads; default-src 'none'; script-src 'unsafe-inline' ${origin}/assets/frame.js ${origin}/d/; style-src 'unsafe-inline' ${origin}/d/; connect-src ${origin}/d/ blob: data:; frame-ancestors 'self'; base-uri 'none'; form-action 'none'`);
      res.end(await readFile(new URL('frame.html', site))); return;
    }
    res.setHeader('content-security-policy', "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; frame-src 'self'; base-uri 'none'");
    res.end(await readFile(new URL('view.html', site)));
  } catch (error) { res.writeHead(500).end(String(error)); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const base = `http://127.0.0.1:${server.address().port}`;
const browser = await chromium.launch({ headless: true });
try {
  const page = await browser.newPage({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.goto(base + mount + 'new');
  const host = () => page.frames().find(frame => frame !== page.mainFrame() && frame.url().includes('astrion-frame='));
  await page.locator('#device-frame').waitFor({ state: 'visible' });
  await host().locator('#push').waitFor();
  const first = await host().evaluate(() => window.fixtureId);
  await host().locator('#push').click();
  await page.waitForURL('**/conv_test?workspace_id=w');
  assert.equal(await page.locator('iframe').count(), 1);
  assert.equal(await host().evaluate(() => window.fixtureId), first);
  assert.equal(await page.locator('#notice').isVisible(), false);
  await host().locator('#replace').click();
  await page.waitForURL('**/conv_replaced');
  await page.goBack();
  await page.waitForURL('**/new');
  await host().waitForFunction(() => window.fixtureLocation.pathname === '/new');
  await page.goForward();
  await page.waitForURL('**/conv_replaced');
  await host().waitForFunction(() => history.state.conversation === 2);
  await host().locator('#hash').click();
  await page.waitForURL('**/conv_replaced#anchor');
  assert.equal(await page.locator('iframe').count(), 1);
  delay = 300;
  await host().locator('#settings').click();
  assert.equal(await page.locator('#notice').isVisible(), false);
  assert.equal(await page.locator('#device-frame').first().isVisible(), true);
  await page.waitForURL('**/settings/models?tab=2');
  assert.notEqual(await host().evaluate(() => window.fixtureId), first);
  assert.equal(await page.locator('iframe').count(), 1);
  await host().locator('#fail').click();
  await page.locator('#status').filter({ hasText: '503' }).waitFor();
  assert.equal(await page.locator('iframe').count(), 1);
  assert.match(page.url(), /settings\/models\?tab=2$/);
  await page.getByRole('button', { name: 'Remote 操作', exact: true }).click();
  await page.getByRole('link', { name: '返回设备列表', exact: true }).waitFor({ state: 'visible' });
  const previous = await host().evaluate(() => window.fixtureId);
  await page.getByRole('button', { name: '刷新当前页面', exact: true }).click();
  await page.waitForFunction(() => document.querySelectorAll('iframe').length === 2);
  assert.equal(await page.locator('#device-frame').first().isVisible(), true);
  await page.waitForFunction(() => document.querySelectorAll('iframe').length === 1);
  assert.notEqual(await host().evaluate(() => window.fixtureId), previous);
  assert.match(page.url(), /settings\/models\?tab=2$/);
  // Pointer movement must move the ball without opening its actions.
  const toggle = page.locator('#remote-navigation-toggle');
  const box = await toggle.boundingBox();
  await page.mouse.move(box.x + 24, box.y + 24); await page.mouse.down();
  await page.mouse.move(45, 160, { steps: 8 }); await page.mouse.up();
  assert.equal(await toggle.getAttribute('aria-expanded'), 'false');
  assert.ok((await toggle.boundingBox()).x < box.x);
  await toggle.focus(); await page.keyboard.press('ArrowDown');
  assert.equal(await toggle.getAttribute('aria-expanded'), 'true');
  await page.keyboard.press('Escape'); assert.equal(await toggle.getAttribute('aria-expanded'), 'false');
  await toggle.click();
  await page.getByRole('link', { name: '返回设备列表', exact: true }).waitFor({ state: 'visible' });
  await page.screenshot({ path: fileURLToPath(new URL('navigation-mobile.png', import.meta.url)) });
  await page.getByRole('link', { name: '返回设备列表', exact: true }).click();
  await page.waitForURL(base + '/');
  assert.deepEqual(errors, []);
  console.log(JSON.stringify({ passed: true, cases: ['opaque SPA push/replace', 'back/forward state', 'hash', 'full navigation preserves old frame', 'failure preserves route', 'floating refresh', 'drag and keyboard', 'return to device list'], requests }));
} finally { await browser.close(); await new Promise(resolve => server.close(resolve)); }
