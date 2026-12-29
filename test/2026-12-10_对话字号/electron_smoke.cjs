// Run with the Electron executable from the repository root.
const assert = require('node:assert/strict');
const { createServer } = require('node:http');
const { mkdtempSync, readFileSync } = require('node:fs');
const { tmpdir } = require('node:os');
const { extname, join } = require('node:path');
const { setTimeout: delay } = require('node:timers/promises');
const { app, ipcMain, Notification, shell, webContents } = require('electron');
const { buildSync } = require('esbuild');
const sass = require('sass');

app.setPath('userData', mkdtempSync(join(tmpdir(), 'astrion-font-size-')));
const script = buildSync({
  entryPoints: ['static/src/utils/conversationFontSize.ts'],
  bundle: true,
  format: 'iife',
  globalName: 'fontSize',
  write: false
}).outputFiles[0].text;
const css = sass.compile('static/src/styles/index.scss').css;
const dist = process.env.ASTRION_TEST_DIST || 'static/dist';
const manifest = JSON.parse(readFileSync(join(dist, '.vite/manifest.json'), 'utf8'));
const entry = manifest['static/src/main.ts'];
let savedSize = 15;
let savedFamily = 'serif';
const saves = [];

const server = createServer(async (request, response) => {
  const pathname = new URL(request.url, 'http://localhost').pathname;
  if (pathname === '/settings/appearance' || pathname === '/settings/asta') {
    return response.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' }).end(`<!doctype html>
      ${entry.css.map((file) => `<link rel="stylesheet" href="/static/dist/${file}">`).join('')}
      <div id="app"></div><script type="module" src="/static/dist/${entry.file}"></script>`);
  }
  if (/^\/static\/dist\/assets\/[\w.-]+$/.test(pathname)) {
    const file = pathname.slice('/static/dist/'.length);
    const type = { '.js': 'text/javascript', '.css': 'text/css', '.woff2': 'font/woff2' }[extname(file)];
    try {
      const content = readFileSync(join(dist, file));
      return response.writeHead(200, { 'Content-Type': type || 'application/octet-stream' }).end(content);
    } catch {
      return response.writeHead(404).end();
    }
  }
  if (pathname.startsWith('/api/')) {
    if (pathname === '/api/personalization' && request.method === 'POST') {
      let body = '';
      for await (const chunk of request) body += chunk;
      const patch = JSON.parse(body);
      saves.push(patch);
      savedSize = patch.conversation_font_size ?? savedSize;
      savedFamily = patch.conversation_font_family ?? savedFamily;
    }
    if (pathname === '/api/asta') {
      return response.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify({
        success: true, name: 'Asta', conversation_id: 'conv_asta_fixture', settings: {
          model: '', enabled: false, notifications: true, idle_compression_tokens: 150000,
          hard_compression_tokens: 400000, appearance: { material: 'gloss', palette: 'apricot', blush: true, seams: true }
        }
      }));
    }
    return response.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify({
      success: true,
      csrf_token: 'test-csrf-token',
      session: { role: 'admin' },
      data: { conversation_font_size: savedSize, conversation_font_family: savedFamily, ui_locale: 'zh-CN' }
    }));
  }
  if (request.url === '/setting.js') return response.writeHead(200, { 'Content-Type': 'text/javascript' }).end(script);
  if (request.url === '/app.css') return response.writeHead(200, { 'Content-Type': 'text/css' }).end(css);
  response.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' }).end(`<!doctype html>
    <link rel="stylesheet" href="/app.css">
    <div id="outside">Sidebar label</div>
    <button class="conversation-ribbon__selector">Title</button>
    <div class="stadium-input-wrapper"><textarea class="stadium-input">Draft</textarea></div>
    <div class="chat-area-shell"><main class="messages-area">
      <div class="user-message"><div class="message-text" id="user">User message</div></div>
      <div class="text-output"><div class="text-content"><h2>Heading</h2><p id="reply">Reply with <code>inline</code> code</p>
        <table><tbody><tr><td>Cell</td></tr></tbody></table>
        <div class="code-block-wrapper"><pre><code>code block</code></pre></div>
      </div></div>
    </main></div>
    <script src="/setting.js"></script>
    <script>
      window.instance = Math.random();
      window.ipcSizes = [];
      window.ipcFonts = [];
      window.astrionWindow?.onConversationFontFamilyChange((font) => window.ipcFonts.push(font));
      window.astrionWindow?.onConversationFontSizeChange((size) => window.ipcSizes.push(size));
      fontSize.installFontPreferences({ includeConversationSize: Boolean(window.astrionWindow) });
    </script>`);
});

async function until(check, expected) {
  const deadline = Date.now() + 4000;
  do {
    if (await check() === expected) return;
    await delay(25);
  } while (Date.now() < deadline);
  assert.equal(await check(), expected);
}

async function renderer(tab) {
  const find = () => webContents.getAllWebContents().find((contents) => {
    const url = contents.getURL();
    return url && new URL(url).searchParams.get('tab') === tab && !contents.isLoadingMainFrame();
  });
  await until(() => Boolean(find()), true);
  return find();
}

function sizes(contents) {
  return contents.executeJavaScript(`['#outside', '#user', '#reply', 'h2', 'p code', 'td', 'pre'].map(
    selector => getComputedStyle(document.querySelector(selector)).fontSize
  )`);
}

async function select(settings, label, prefix) {
  const trigger = JSON.stringify(`button[aria-label="${label}"]`);
  await until(() => settings.executeJavaScript(`Boolean(document.querySelector(${trigger}))`), true);
  await settings.executeJavaScript(`document.querySelector(${trigger}).click()`);
  const choice = `[...document.querySelectorAll('[role="option"]')].find(
    option => option.textContent.trim().startsWith(${JSON.stringify(prefix)})
  )`;
  await until(() => settings.executeJavaScript(`Boolean(${choice})`), true);
  await settings.executeJavaScript(`(${choice}).click()`);
}

async function run() {
  await app.whenReady();
  ipcMain.handle('quick:info', () => ({ enabled: false }));
  ipcMain.handle('quick:permissions', () => ({}));
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const { createMainWindow } = await import('../../desktop-electron/src/window.js');
  const window = createMainWindow(server.address().port);
  const chrome = window.contentView.children[0].webContents;
  if (chrome.isLoadingMainFrame()) await new Promise((resolve) => chrome.once('did-finish-load', resolve));
  assert.match(await chrome.executeJavaScript('getComputedStyle(document.body).fontFamily'), /system-ui/);
  assert.equal(await chrome.executeJavaScript('fontSize.conversationFontFamily.value'), 'sans-serif');
  const tabs = [
    { key: 'agent', kind: 'conv', conversation_id: 'conv_agent', workspace_id: 'workspace', placement: 'main' },
    { key: 'chat', kind: 'conv', conversation_id: 'conv_chat', conversation_kind: 'chat', placement: 'detached' },
    { key: 'settings', kind: 'page', route: '/settings/appearance', placement: 'main' }
  ];
  for (const [revision, active] of ['agent', 'settings'].entries()) {
    const snapshot = { revision, tabs, active_key: active, workspace_id: 'workspace' };
    await chrome.executeJavaScript(`window.astrionShell.forwardTabsState(${JSON.stringify(snapshot)})`);
    await renderer(active);
  }
  const [agent, chat, settings] = await Promise.all(tabs.map((tab) => renderer(tab.key)));
  const instance = await agent.executeJavaScript('window.instance');
  const baseline = await sizes(agent);
  assert.deepEqual(baseline, ['16px', '15px', '15px', '22.5px', '13.5px', '14px', '15px']);

  const pendingLoad = await agent.executeJavaScript('fontSize.readConversationFontSizeCache()');
  await select(settings, '对话字号', '24 px');
  for (const contents of [agent, chat]) {
    await until(() => contents.executeJavaScript('window.ipcSizes.at(-1)'), 24);
    await until(() => contents.executeJavaScript('fontSize.conversationFontSize.value'), 24);
    assert.deepEqual(await sizes(contents), ['16px', '24px', '24px', '36px', '21.6px', '22.4px', '24px']);
  }
  await agent.executeJavaScript(`fontSize.hydrateConversationFontSize(15, ${JSON.stringify(pendingLoad)})`);
  assert.equal(await agent.executeJavaScript('fontSize.conversationFontSize.value'), 24);
  assert.equal(await agent.executeJavaScript('window.instance'), instance);

  await until(() => savedSize, 24);
  assert.deepEqual(saves.at(-1), { conversation_font_size: 24 });
  await select(settings, '对话字号', '13 px');
  await until(() => agent.executeJavaScript('fontSize.conversationFontSize.value'), 13);
  assert.equal((await sizes(agent))[2], '13px');
  await select(settings, '对话字号', '15 px');
  await until(() => chat.executeJavaScript('fontSize.conversationFontSize.value'), 15);
  assert.deepEqual(await sizes(chat), baseline);
  await until(() => savedSize, 15);
  const families = contents => contents.executeJavaScript(`['#outside', '#user', '#reply', 'p code', 'pre'].map(
    selector => getComputedStyle(document.querySelector(selector)).fontFamily
  )`);
  const savedFamilies = await families(agent);
  assert.match(savedFamilies[0], /Iowan Old Style/);
  assert.equal(savedFamilies[0], savedFamilies[1]);
  const controlFonts = contents => contents.executeJavaScript(`['button', 'textarea'].map(
    selector => getComputedStyle(document.querySelector(selector)).fontFamily
  )`);
  const shellFont = () => chrome.executeJavaScript('getComputedStyle(document.body).fontFamily');
  await until(shellFont, savedFamilies[0]);
  await select(settings, '全局字体', '无衬线');
  for (const contents of [agent, chat]) {
    await until(() => contents.executeJavaScript('window.ipcFonts.at(-1)'), 'sans-serif');
    await until(() => contents.executeJavaScript('fontSize.conversationFontFamily.value'), 'sans-serif');
    const [outside, user, reply, inline, pre] = await families(contents);
    assert.match(user, /system-ui/);
    assert.equal(reply, user);
    assert.equal(outside, user);
    assert.deepEqual(await controlFonts(contents), [user, user]);
    assert.deepEqual([inline, pre], savedFamilies.slice(3));
    await until(shellFont, user);
    assert.equal(await settings.executeJavaScript('getComputedStyle(document.querySelector(".stg-shell")).fontFamily'), user);
    assert.deepEqual(await sizes(contents), baseline);
  }
  await until(() => savedFamily, 'sans-serif');
  assert.deepEqual(saves.at(-1), { conversation_font_family: 'sans-serif' });
  await settings.loadURL(settings.getURL());
  await until(() => settings.executeJavaScript(`document.querySelector('button[aria-label="全局字体"]')?.textContent.trim()`), '无衬线');
  await select(settings, '全局字体', '有衬线');
  await until(() => savedFamily, 'serif');
  await until(shellFont, savedFamilies[0]);
  assert.deepEqual(await families(agent), savedFamilies);
  assert.deepEqual(await controlFonts(chat), [savedFamilies[0], savedFamilies[0]]);
  console.log('PASS: font size and family save independently and update background and detached views.');

  if (process.argv.includes('--font-only')) return;
  if (process.platform === 'darwin') {
    const native = require('../../desktop-electron/.cache/notification-permission.node');
    const actual = await native.getPermission();
    assert.ok(['authorized', 'denied', 'notDetermined'].includes(actual), `macOS permission result: ${actual}`);
    let simulated = 'denied';
    native.getPermission = async () => simulated;
    const opened = [];
    shell.openExternal = async url => { opened.push(url); };
    await settings.loadURL(`http://127.0.0.1:${server.address().port}/settings/asta?tab=settings`);
    const button = `Array.from(document.querySelectorAll('button')).find(button => button.textContent.trim() === '打开系统通知设置')`;
    const hasButton = () => settings.executeJavaScript(`Boolean(${button})`);
    const pageText = text => settings.executeJavaScript(`document.body.innerText.includes(${JSON.stringify(text)})`);
    await until(() => pageText('未授权'), true);
    await until(hasButton, true);
    await settings.executeJavaScript(`(${button}).click()`);
    await until(() => opened.length, 1);
    assert.match(opened[0], /^x-apple\.systempreferences:.*[Nn]otifications/);
    await assert.rejects(agent.executeJavaScript('window.astrionNotificationPermissions.openSettings()'), /untrusted sender/);
    simulated = 'authorized';
    await settings.executeJavaScript(`window.dispatchEvent(new Event('focus'))`);
    await until(() => pageText('已授权'), true);
    assert.equal(await hasButton(), false);
    Notification.isSupported = () => false;
    await settings.executeJavaScript(`window.dispatchEvent(new Event('focus'))`);
    await until(() => pageText('当前环境不支持查询通知权限'), true);
    assert.equal(await hasButton(), false);
    console.log(`PASS: macOS native permission query returned ${actual}. Settings refresh and navigation passed with simulated states.`);
  }
}

run().then(() => app.exit(0)).catch((error) => {
  console.error(error);
  app.exit(1);
});
