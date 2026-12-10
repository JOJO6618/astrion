const { _electron } = require('playwright');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const repository = path.resolve(__dirname, '../..');
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
async function main() {
  const root = fs.mkdtempSync(path.join(__dirname, 'electron-run-'));
  const directory = name => { const result = path.join(root, name); fs.mkdirSync(result, { recursive: true }); return result; };
  const home = directory('home'), temporary = directory('tmp'), profile = directory('profile'), project = directory('project'), dataRoot = directory('runtime');
  const data = directory('runtime/host/data'), config = directory('runtime/config'); directory('runtime/host/logs'); directory('runtime/host/data/asta');
  fs.writeFileSync(path.join(data, 'asta/state.json'), JSON.stringify({ default_root: project }));
  const requests = []; let modelOrigin;
  const model = http.createServer(async (request, response) => {
    if (request.method !== 'POST' && request.url !== '/fixture') { response.writeHead(404).end(); return; }
    if (request.url === '/fixture') { response.writeHead(200, { 'content-type': 'text/html' }); response.end('<!doctype html><title>Isolated Asta browser</title><h1>Asta browser fixture</h1>'); return; }
    let text = ''; for await (const chunk of request) text += chunk;
    const body = JSON.parse(text); requests.push(body);
    const latest = body.messages.at(-1);
    const tool = latest.role !== 'tool';
    const notify = latest.content === 'Foreground notification fixture';
    const reply = notify ? 'Asta foreground notification fixture' : `Desktop fixture reply [local browser](${modelOrigin}/fixture)`;
    const delta = tool ? { tool_calls: [{ index: 0, id: `desktop-send-${requests.length}`, type: 'function', function: { name: 'send_message_to_user', arguments: JSON.stringify({ intent: '回复用户', type: 'text', text: reply, ...(notify ? { notify: true } : {}) }) } }] } : { content: 'INTERNAL DESKTOP FINAL' };
    response.writeHead(200, { 'content-type': 'text/event-stream' });
    if (tool) {
      const call = delta.tool_calls[0], raw = call.function.arguments;
      for (let offset = 0; offset < raw.length; offset += 80) {
        if (response.destroyed) return;
        const fragment = { ...call, function: { ...call.function, arguments: raw.slice(offset, offset + 80) } };
        if (offset) { delete fragment.id; delete fragment.type; delete fragment.function.name; }
        response.write(`data: ${JSON.stringify({ choices: [{ index: 0, delta: { tool_calls: [fragment] }, finish_reason: null }] })}\n\n`);
        await delay(800);
      }
    }
    response.end(`data: ${JSON.stringify({ choices: [{ index: 0, delta: {}, finish_reason: tool ? 'tool_calls' : 'stop' }] })}\n\ndata: [DONE]\n\n`);
  });
  await new Promise(resolve => model.listen(0, '127.0.0.1', resolve)); modelOrigin = `http://127.0.0.1:${model.address().port}`;
  fs.writeFileSync(path.join(config, 'host_workspaces.json'), JSON.stringify({ auto_default_workspace: true, default_workspace_id: 'desktop-asta-fixture', workspaces: [{ id: 'desktop-asta-fixture', label: 'Desktop fixture', path: project, is_default: true }] }));
  fs.writeFileSync(path.join(config, 'custom_models.json'), JSON.stringify({ models: [{ model_name: 'desktop-asta-model', model_id: 'fixture', url: modelOrigin, apikey: 'synthetic' }] }));
  fs.writeFileSync(path.join(data, 'personalization.json'), JSON.stringify({ default_model: 'desktop-asta-model', self_identify: 'Desktop fixture', auto_generate_title: false }));
  const electronPath = path.join(fs.realpathSync(path.join(repository, 'node_modules/..')), 'desktop-electron/node_modules/electron/dist/Electron.app/Contents/MacOS/Electron');
  const executablePath = fs.existsSync(electronPath) ? electronPath : path.resolve(repository, '../../..', 'desktop-electron/node_modules/electron/dist/Electron.app/Contents/MacOS/Electron');
  // node_modules is linked to the main workspace; resolve its parent to find its Electron runtime.
  const mainWorkspace = path.dirname(fs.realpathSync(path.join(repository, 'node_modules')));
  const executable = fs.existsSync(executablePath) ? executablePath : path.join(mainWorkspace, 'desktop-electron/node_modules/electron/dist/Electron.app/Contents/MacOS/Electron');
  const packagedApp = process.env.ASTRION_TEST_APP;
  const runtimeOverrides = packagedApp ? {} : { ASTRION_RUST_BACKEND_BIN: path.join(repository, 'backend-rust/target/debug/astrion-headless'), ASTRION_RUST_STATIC_ROOT: path.join(repository, 'static'), ASTRION_RUST_RESOURCE_ROOT: repository };
  let app, backendPid; const errors = [], output = [];
  try {
    app = await _electron.launch({ executablePath: packagedApp ? path.join(packagedApp, 'Contents/MacOS/Astrion') : executable, args: packagedApp ? [] : [path.join(repository, 'desktop-electron')], cwd: repository, env: { PATH: process.env.PATH, HOME: home, USER: process.env.USER, LOGNAME: process.env.LOGNAME, SHELL: '/bin/sh', TMPDIR: temporary, LANG: 'en_US.UTF-8', ASTRION_DESKTOP_BACKEND: 'rust', ...runtimeOverrides, ASTRION_DESKTOP_DATA_ROOT: dataRoot, ASTRION_ELECTRON_USER_DATA: profile, ASTRION_DESKTOP_INITIAL_WORKSPACE: project, ASTRION_DESKTOP_SETTINGS_FILE: path.join(profile, 'rundata_settings.json'), ASTRION_QUICK_SETTINGS_FILE: path.join(profile, 'quick-entry.json'), ASTRION_QUICK_DISCOVERY_FILE: path.join(profile, 'quick-entry-gateway.json'), DATA_DIR: data, LOGS_DIR: path.join(dataRoot, 'host/logs'), DEPLOY_CONFIG_DIR: config, HOST_WORKSPACES_FILE: path.join(config, 'host_workspaces.json'), ELECTRON_ENABLE_LOGGING: '1' }, timeout: 20000 });
    app.process().stderr.on('data', chunk => { output.push(String(chunk)); fs.appendFileSync(path.join(root, 'electron.log'), String(chunk)); });
    fs.writeFileSync(path.join(root, 'process.json'), JSON.stringify({ pid: app.process().pid }));
    let port;
    for (let i = 0; i < 200; i++) { try { port = JSON.parse(fs.readFileSync(path.join(profile, 'backend-port.json'), 'utf8')).port; } catch {} if (port) break; await delay(100); }
    assert.ok(port, 'Isolated backend must start');
    const origin = `http://127.0.0.1:${port}`;
    backendPid = (await (await fetch(origin + '/api/host-mode-enabled')).json()).pid;
    await app.evaluate(async ({ session }, origin) => {
      const token = (await (await session.defaultSession.fetch(origin + '/api/csrf-token')).json()).token;
      const response = await session.defaultSession.fetch(origin + '/api/conversation-tabs/commands', { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': token }, body: JSON.stringify({ command_id: 'asta-desktop-fixture-page', action: 'page', payload: { page: '/asta' } }) });
      if (!response.ok) throw new Error(await response.text());
    }, origin);
    let page;
    for (let i = 0; i < 200; i++) { page = app.context().pages().find(p => new URL(p.url()).pathname === '/asta'); if (page) break; await delay(100); }
    assert.ok(page, 'Production shell must open an Asta content view');
    console.log('Electron Asta page opened');
    page.setDefaultTimeout(10000);
    page.on('pageerror', error => errors.push(error.message));
    await page.getByRole('button', { name: '启用 Asta', exact: true }).click();
    await page.getByText('Desktop fixture reply', { exact: false }).waitFor({ state: 'visible' });
    assert.equal(await page.getByText('INTERNAL DESKTOP FINAL').count(), 0);
    const readSnapshot = () => app.evaluate(async ({ session }, origin) => (await session.defaultSession.fetch(origin + '/api/asta')).json(), origin);
    for (let i = 0; i < 100 && (await readSnapshot()).running; i++) await delay(100);
    assert.equal((await readSnapshot()).error, null);
    assert.equal(await page.getByRole('button', { name: '停止', exact: true }).count(), 0);
    assert.equal(await page.locator('.asta-compose-shell').evaluate(el => getComputedStyle(el).borderRadius), '18px');
    assert.equal(await page.locator('.asta-shell').getAttribute('data-follow-state'), 'locked');
    await page.screenshot({ path: path.join(root, 'desktop-asta.png') });
    const chrome = app.context().pages().find(p => new URL(p.url()).pathname === '/chrome');
    assert.ok(chrome, 'Desktop chrome must be mounted');
    const browserToggle = chrome.locator('.conversation-sidebar-controls button[aria-pressed]');
    await browserToggle.click();
    await page.locator('.app-root.native-browser-visible').waitFor({ state: 'visible' });
    await browserToggle.click();
    await page.locator('.app-root.native-browser-visible').waitFor({ state: 'hidden' });
    await page.getByRole('link', { name: 'local browser', exact: true }).click();
    let browserPage;
    for (let i = 0; i < 100; i++) { browserPage = app.context().pages().find(p => p.url() === `${modelOrigin}/fixture`); if (browserPage) break; await delay(100); }
    fs.writeFileSync(path.join(root, 'browser-diagnostics.json'), JSON.stringify({ pages: app.context().pages().map(p => p.url()), renderer: await page.evaluate(() => { const stores = document.querySelector('#app').__vue_app__.config.globalProperties.$pinia._s; const tabs = stores.get('conversationTabs'); const browser = stores.get('nativeBrowser'); return { hydrated: tabs?.hydrated, ownsView: tabs?.ownsView, viewTab: tabs?.viewTab, browserOpen: browser?.open, browserError: browser?.error }; }), contents: await app.evaluate(({ webContents }) => webContents.getAllWebContents().map(w => ({ id: w.id, url: w.getURL() }))) }, null, 2));
    assert.ok(browserPage, 'Asta message link must open in the real native browser');
    await browserPage.getByRole('heading', { name: 'Asta browser fixture', exact: true }).waitFor();
    const navigation = await app.evaluate(async ({ session }, origin) => (await session.defaultSession.fetch(`${origin}/api/conversation-tabs`)).json(), origin);
    assert.ok(navigation.tabs.some(tab => tab.page_type === 'asta' && tab.browser_scope?.conversation), JSON.stringify(navigation));
    // Observe actual native Notification objects; the original show implementation still runs.
    await app.evaluate(({ Notification, BaseWindow }) => {
      globalThis.__astaNativeNotices = [];
      const original = Notification.prototype.show;
      Notification.prototype.show = function (...args) {
        const row = { title: this.title, body: this.body, called: true }; globalThis.__astaNativeNotices.push(row);
        this.once('show', () => { row.shown = true; });
        this.once('failed', (_, error) => { row.error = String(error); });
        return original.apply(this, args);
      };
      const main = BaseWindow.getFocusedWindow() || BaseWindow.getAllWindows().find(window => window.isVisible());
      main?.focus();
    });
    const sent = await app.evaluate(async ({ session }, origin) => {
      const token = (await (await session.defaultSession.fetch(`${origin}/api/csrf-token`)).json()).token;
      const response = await session.defaultSession.fetch(`${origin}/api/asta/messages`, { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': token }, body: JSON.stringify({ message_id: 'desktop-foreground-probe', message: 'Foreground notification fixture' }) });
      return { status: response.status, body: await response.json() };
    }, origin);
    assert.equal(sent.status, 200, JSON.stringify(sent));
    for (let i = 0; i < 100; i++) { if ((await app.evaluate(() => globalThis.__astaNativeNotices)).some(row => row.shown)) break; await delay(100); }
    const notices = await app.evaluate(({ Notification, BaseWindow }) => ({ supported: Notification.isSupported(), focused: !!BaseWindow.getFocusedWindow(), notices: globalThis.__astaNativeNotices }));
    assert.equal(notices.focused, true, 'Astrion must have a foreground window');
    assert.equal(notices.notices.length, 1, 'Only the explicit notification should be delivered');
    assert.equal(notices.notices[0].body, 'Asta foreground notification fixture');
    assert.equal(notices.notices[0].shown, true, 'The foreground outbox must reach a real native notification');
    assert.deepEqual(errors, []);
    fs.writeFileSync(path.join(root, 'result.json'), JSON.stringify({ passed: true, origin, browser: browserPage.url(), navigation, notices, errors, nativeShown: notices.notices.some(row => row.shown), identity: packagedApp ? 'Locally packaged Astrion with isolated data and Electron profile' : 'Electron development runtime; not the packaged Astrion notification identity', packagedApp: packagedApp || null }, null, 2));
    console.log(`Electron Asta navigation/browser passed; native show observed=${notices.notices.some(row => row.shown)}. Evidence: ${path.relative(repository, root)}`);
  } catch (error) { fs.writeFileSync(path.join(root, 'failure.txt'), error.stack || String(error)); throw error; }
  finally { fs.writeFileSync(path.join(root, 'electron.log'), output.join('')); if (backendPid) { try { process.kill(backendPid, 'SIGTERM'); } catch (error) { if (error.code !== 'ESRCH') throw error; } } if (app) { await app.evaluate(({ app }) => app.exit(0)).catch(() => {}); await app.close().catch(() => {}); } model.closeAllConnections(); await new Promise(resolve => model.close(resolve)); }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
