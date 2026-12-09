const { chromium, expect } = require('playwright/test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const net = require('node:net');
const { spawn } = require('node:child_process');
const extras = require('./ui_extras.cjs');
const performanceProbe = require('./ui_performance.cjs');
const layout = require('./ui_layout.cjs');
const cards = require('./ui_cards.cjs');
const actorPlace = require('../2026-12-09_Asta_形象位置/ui_actor_place.cjs');
const activity = process.env.ASTRION_TEST_ACTIVITY === '1' ? require('../2026-12-09_Asta_活动状态/ui_activity.cjs') : null;
const repository = path.resolve(__dirname, '../..');
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
async function freePort() {
  const server = net.createServer();
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const port = server.address().port; await new Promise(resolve => server.close(resolve)); return port;
}
async function main() {
  const root = fs.mkdtempSync(path.join(__dirname, 'ui-run-'));
  const project = path.join(root, 'project'), data = path.join(root, 'data'), config = path.join(root, 'config');
  for (const dir of [project, data, config, path.join(data, 'asta')]) fs.mkdirSync(dir, { recursive: true });
  // Pin Asta's Default to this fixture so enabling it cannot create or use the account's real Default.
  fs.writeFileSync(path.join(data, 'asta/state.json'), JSON.stringify({ default_root: project }));
  fs.writeFileSync(path.join(data, 'personalization.json'), JSON.stringify({ default_model: 'asta-ui-model', self_identify: 'Fixture Asta', enabled: true, send_shortcut: 'enter' }));
  extras.prepare(project, data, repository);
  let extra;
  let count = 0, welcomed = false;
  const modelRequests = [];
  const responsesProtocol = !!activity || process.env.ASTRION_TEST_PROTOCOL === 'responses';
  const activityModel = activity?.controlledModel();
  const modelKey = responsesProtocol ? 'fixture/fixture' : 'asta-ui-model';
  const model = http.createServer(async (request, response) => {
    if (request.method !== 'POST') { response.writeHead(404).end(); return; }
    const isResponses = request.url.endsWith('/responses');
    let raw = ''; for await (const chunk of request) raw += chunk;
    const body = JSON.parse(raw); modelRequests.push(body); const turn = ++count;
    const last = isResponses ? body.input.at(-1) : body.messages.at(-1);
    if (isResponses) {
      if (last.type === 'function_call_output') last.role = 'tool';
      if (Array.isArray(last.content)) last.content = last.content.map(part => part.text || '').join('');
    }
    if (activityModel?.intercept(response)) {
      assert.ok(isResponses, `Fixture expected Responses, received ${request.url}`);
      return;
    }
    const event = value => response.write('data: ' + JSON.stringify(value) + '\n\n');
    const complete = () => event({ type: 'response.completed', response: { status: 'completed', output: [], usage: { input_tokens: 100, output_tokens: 10, total_tokens: 110 } } });
    const item = (index, args) => ({ type: 'function_call', id: 'fc_' + turn + '_' + index, call_id: 'call_' + turn + '_' + index, name: 'send_message_to_user', arguments: args, status: 'completed' });
    if (last.role === 'user' && last.content === 'wait fixture') { response.writeHead(200, { 'content-type': 'text/event-stream' }); response.write(': waiting for disable\n\n'); return; }
    if (last.role === 'user' && last.content === 'stream fixture') {
      response.writeHead(200, { 'content-type': 'text/event-stream' });
      const args = JSON.stringify({ intent: '流式追底测试', type: 'text', text: Array.from({ length: 80 }, (_, i) => `Stream line ${i}: content grows without breaking follow lock.\n`).join('') });
      if (isResponses) event({ type: 'response.output_item.added', output_index: 0, item: item(0, '') });
      for (let offset = 0; offset < args.length; offset += 120) {
        if (response.destroyed) return;
        const call = { index: 0, ...(offset === 0 ? { id: `stream-${turn}`, type: 'function' } : {}), function: { ...(offset === 0 ? { name: 'send_message_to_user' } : {}), arguments: args.slice(offset, offset + 120) } };
        if (isResponses) event({ type: 'response.function_call_arguments.delta', item_id: item(0, '').id, output_index: 0, delta: args.slice(offset, offset + 120) });
        else response.write(`data: ${JSON.stringify({ choices: [{ index: 0, delta: { tool_calls: [call] }, finish_reason: null }] })}\n\n`);
        await delay(100);
      }
      if (isResponses) { event({ type: 'response.output_item.done', output_index: 0, item: item(0, args) }); complete(); response.end(); }
      else response.end(`data: ${JSON.stringify({ choices: [{ index: 0, delta: {}, finish_reason: 'tool_calls' }] })}\n\ndata: [DONE]\n\n`); return;
    }
    const calls = last.role === 'user' && last.content === 'show extras' ? [...extra.calls] : [{ intent: '回复用户', type: 'text', text: 'Visible fixture reply' }];
    if (!welcomed) {
      welcomed = true;
      calls.push({ intent: '提供形象编辑', type: 'card', card: { type: 'avatar' } });
      calls.push({ intent: '询问偏好', type: 'card', card: { type: 'ask_user', question: 'Fixture choice?', options: ['First fixture choice', 'Second fixture choice'] } });
    }
    const toolCalls = last.role !== 'tool';
    const delta = toolCalls ? { tool_calls: calls.map((args, index) => ({ index, id: `fixture-${turn}-${index}`, type: 'function', function: { name: 'send_message_to_user', arguments: JSON.stringify(args) } })) } : {};
    response.writeHead(200, { 'content-type': 'text/event-stream' });
    if (isResponses) {
      if (toolCalls) calls.forEach((args, index) => { event({ type: 'response.output_item.added', output_index: index, item: item(index, '') }); event({ type: 'response.output_item.done', output_index: index, item: item(index, JSON.stringify(args)) }); });
      complete(); response.end(); return;
    }
    response.end(`data: ${JSON.stringify({ choices: [{ index: 0, delta, finish_reason: null }] })}\n\ndata: ${JSON.stringify({ choices: [{ index: 0, delta: {}, finish_reason: toolCalls ? 'tool_calls' : 'stop' }], usage: { prompt_tokens: 100, completion_tokens: 10, total_tokens: 110 } })}\n\ndata: [DONE]\n\n`);
  });
  await new Promise(resolve => model.listen(0, '127.0.0.1', resolve));
  fs.writeFileSync(path.join(config, 'host_workspaces.json'), JSON.stringify({ auto_default_workspace: true, default_workspace_id: 'asta-ui-fixture', workspaces: [{ id: 'asta-ui-fixture', label: 'Asta UI fixture', path: project, is_default: true }] }));
  fs.writeFileSync(path.join(config, 'custom_models.json'), JSON.stringify({ models: [{ model_name: 'asta-ui-model', model_id: 'fixture', url: `http://127.0.0.1:${model.address().port}`, apikey: 'synthetic' }] }));
  if (responsesProtocol) {
    fs.writeFileSync(path.join(config, 'providers_catalog.json'), JSON.stringify({ providers: [{ id: 'fixture', protocol_map: { fixture: 'responses' } }] }));
    fs.writeFileSync(path.join(data, 'providers.json'), JSON.stringify({ providers: { fixture: { catalog_id: 'fixture', base_url: 'http://127.0.0.1:' + model.address().port, api_key: 'synthetic', models: [{ id: 'fixture' }] } } }));
    fs.writeFileSync(path.join(data, 'personalization.json'), JSON.stringify({ default_model: modelKey, self_identify: 'Fixture Asta', enabled: true, send_shortcut: 'enter' }));
  }
  if (responsesProtocol) {
    for (const entry of ['prompts', 'agentskills']) fs.symlinkSync(path.join(repository, entry), path.join(root, entry), 'dir');
  }
  const origin = `http://127.0.0.1:${await freePort()}`;
  const env = { ...process.env, ASTRION_IGNORE_DOTENV: '1', ASTRION_RESOURCE_ROOT: responsesProtocol ? root : repository, DEPLOY_CONFIG_DIR: config, HOST_WORKSPACES_FILE: path.join(config, 'host_workspaces.json') };
  for (const key of ['ASTRION_DESKTOP_VERSION', 'ASTRION_DESKTOP_BROWSER_TOKEN_FD', 'ASTRION_DESKTOP_BRIDGE_PORT']) delete env[key];
  const log = fs.openSync(path.join(root, 'host.log'), 'w');
  const child = spawn(path.join(repository, 'backend-rust/target/debug/astrion-headless'), ['--web', '--workspace', project, '--data-dir', data, '--static-root', path.join(repository, 'static'), '--port', new URL(origin).port], { cwd: repository, env, stdio: ['ignore', log, log] });
  fs.closeSync(log); fs.writeFileSync(path.join(root, 'process.json'), JSON.stringify({ pid: child.pid, origin }));
  let browser, page; const errors = [], diagnostics = [];
  try {
    let ready = false;
    for (let i = 0; i < 100; i++) {
      assert.equal(child.exitCode, null, fs.readFileSync(path.join(root, 'host.log'), 'utf8'));
      try { ready = (await fetch(`${origin}/api/csrf-token`)).ok; } catch {}
      if (ready) break; await delay(100);
    }
    assert.ok(ready);
    if (activity) {
      const guest = await fetch(`${origin}/api/asta/activity`, { redirect: 'manual', signal: AbortSignal.timeout(3000) });
      assert.ok([302, 303, 401, 403].includes(guest.status), `Guest activity response ${guest.status}`);
      await guest.body?.cancel();
    }
    browser = await chromium.launch({ headless: true, channel: 'chrome' });
    const context = await browser.newContext({ locale: 'zh-CN', viewport: { width: 1280, height: 900 } });
    const token = (await (await context.request.get(`${origin}/api/csrf-token`)).json()).token;
    const headers = { 'X-CSRF-Token': token };
    assert.equal((await context.request.post(`${origin}/host-login`, { headers, data: {} })).status(), 200);
    const identity = await (await context.request.get(`${origin}/api/host/file-attachments`, { headers: { 'X-Astrion-Workspace-Id': 'asta-ui-fixture' } })).json();
    assert.equal(fs.realpathSync(identity.directory), fs.realpathSync(project));
    extra = await extras.configure(context, origin, modelKey);
    const snapshot = async () => (await context.request.get(`${origin}/api/asta`)).json();
    const history = async () => (await context.request.get(`${origin}/api/asta/messages?limit=100`)).json();
    page = await context.newPage();
    if (activity) await activity.instrument(page);
    else await performanceProbe.instrument(page);
    await page.addInitScript(() => {
      window.__menuScrolls = [];
      document.addEventListener('scroll', event => { if (document.querySelector('.ui-popover')) window.__menuScrolls.push({ at: performance.now(), target: event.target?.className || event.target?.nodeName, top: event.target?.scrollTop }); }, true);
    });
    page.on('pageerror', error => errors.push(error.message));
    page.on('console', entry => { if (entry.type() === 'error') diagnostics.push(entry.text()); });
    await page.goto(`${origin}/asta`);
    await page.getByRole('button', { name: '启用 Asta', exact: true }).click();
    await expect(page.getByText('Visible fixture reply', { exact: true })).toBeVisible({ timeout: 20000 });
    await expect(page.getByRole('button', { name: '自定义', exact: true })).toBeVisible();
    await expect(page.getByText('INTERNAL FIXTURE FINAL', { exact: true })).toHaveCount(0);
    await expect.poll(async () => (await snapshot()).running).toBe(false);
    const composer = page.getByRole('textbox', { name: '给 Asta 发消息', exact: true });
    if (activity) {
      await activity.exercise({ page, context, origin, snapshot, composer, model: activityModel, extra });
      assert.deepEqual(errors, []);
      child.kill('SIGTERM');
      await expect.poll(() => page.evaluate(() => window.activityStreamClosed), { timeout: 2500 }).toBe(true);
      console.log('Activity stream closed on Host shutdown.');
      return;
    }
    await composer.fill('Draft retained while answering');
    await page.getByRole('button', { name: 'First fixture choice', exact: true }).click();
    await expect(composer).toHaveValue('Draft retained while answering');
    await expect.poll(async () => (await history()).messages.filter(row => row.role === 'user' && row.text === 'First fixture choice').length).toBe(1);
    await expect.poll(async () => (await snapshot()).running).toBe(false);
    await composer.fill('hello fixture'); await page.getByRole('button', { name: '发送', exact: true }).click();
    await expect(composer).toHaveValue('');
    await expect.poll(async () => (await history()).messages.filter(row => row.role === 'user' && row.text === 'hello fixture').length).toBe(1);
    await expect.poll(async () => (await snapshot()).running).toBe(false);
    await page.getByRole('button', { name: '自定义', exact: true }).click();
    const dialog = page.getByRole('dialog', { name: '名字和形象', exact: true });
    await dialog.getByRole('textbox', { name: '助手名字', exact: true }).fill('Renamed fixture');
    await dialog.getByRole('button', { name: '材质', exact: true }).click();
    await page.getByRole('option', { name: '软陶', exact: true }).click();
    await dialog.getByRole('switch', { name: '腮红', exact: true }).click();
    await dialog.getByRole('button', { name: '保存', exact: true }).click();
    await expect(dialog).toBeHidden({ timeout: 10000 });
    await expect.poll(async () => (await snapshot()).name).toBe('Renamed fixture');
    assert.equal((await snapshot()).settings.appearance.material, 'clay');
    assert.equal((await snapshot()).settings.appearance.blush, false);
    await page.reload(); await expect(page.locator('.asta-name')).toHaveText('Renamed fixture');
    await expect(page.locator('.asta-actor')).toBeVisible();
    await page.locator('.asta-actor').click();
    await actorPlace.exercise({ page, root, composer });
    const themeEvidence = [];
    for (const theme of ['light', 'classic', 'dark']) {
      const freshToken = (await (await context.request.get(`${origin}/api/csrf-token`)).json()).token;
      const saved = await context.request.post(`${origin}/api/personalization`, { headers: { 'X-CSRF-Token': freshToken }, data: { theme } });
      assert.equal(saved.status(), 200); assert.equal((await saved.json()).success, true);
      await page.reload(); await expect(page.locator('.asta-name')).toHaveText('Renamed fixture');
      await expect(page.locator('html')).toHaveAttribute('data-theme', theme);
      await expect(page.locator('body')).toHaveAttribute('data-theme', theme);
      themeEvidence.push({ ...await page.evaluate(theme => ({ theme, panel: getComputedStyle(document.body).getPropertyValue('--surface-panel').trim(), background: getComputedStyle(document.body).backgroundColor }), theme), composer: await layout.checkTheme(page, theme, root) });
      await page.screenshot({ path: path.join(root, `asta-${theme}.png`), fullPage: true });
      await cards.checkWelcome(page, theme, root);
    }
    assert.equal(new Set(themeEvidence.map(row => row.background)).size, 3);
    fs.writeFileSync(path.join(root, 'themes.json'), JSON.stringify(themeEvidence, null, 2));
    await expect(page.locator('body')).toHaveAttribute('data-theme', 'dark');
    await page.setViewportSize({ width: 390, height: 844 });
    await composer.fill('a long draft '.repeat(20)); await expect(page.locator('.asta-compose')).toHaveClass(/is-multiline/);
    await composer.fill('short'); await expect(page.locator('.asta-compose')).not.toHaveClass(/is-multiline/);
    await page.screenshot({ path: path.join(root, 'asta-narrow.png'), fullPage: true });
    await page.setViewportSize({ width: 1280, height: 900 });
    await layout.exercise({ page, root, snapshot, history });
    await performanceProbe.measure(page, root);
    await extras.exercise({ page, context, origin, root, project, snapshot, history, extra });
    assert.deepEqual(errors, []);
    assert.deepEqual(diagnostics.filter(text => /ReferenceError|TypeError|SyntaxError|shader compile failed/.test(text)), []);
    fs.writeFileSync(path.join(root, 'model-requests.json'), JSON.stringify(modelRequests, null, 2));
    console.log(`Asta page interactions passed. Evidence: ${path.relative(repository, root)}`);
  } catch (error) {
    fs.writeFileSync(path.join(root, 'failure.txt'), error.stack || String(error));
    fs.writeFileSync(path.join(root, 'browser-errors.json'), JSON.stringify({ errors, diagnostics, url: page?.url(), menuScrolls: page && !page.isClosed() ? await page.evaluate(() => window.__menuScrolls) : [] }, null, 2));
    if (page && !page.isClosed()) {
      await page.locator('body').ariaSnapshot().then(text => fs.writeFileSync(path.join(root, 'page-snapshot.txt'), text)).catch(() => {});
      await page.screenshot({ path: path.join(root, 'failure.png'), fullPage: true }).catch(() => {});
    }
    throw error;
  } finally {
    await browser?.close();
    if (child.exitCode === null) { const exited = new Promise(resolve => child.once('exit', resolve)); child.kill('SIGTERM'); await Promise.race([exited, delay(5000)]); if (child.exitCode === null) child.kill('SIGKILL'); }
    model.closeAllConnections(); await new Promise(resolve => model.close(resolve));
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
