const { chromium, expect } = require('playwright/test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const net = require('node:net');
const { spawn, spawnSync } = require('node:child_process');

// This test owns its server, port, data, config and project. It never accepts
// an arbitrary Host URL and never attaches to the user's running application.
const repository = path.resolve(__dirname, '../..');
async function port() {
  const server = net.createServer();
  await new Promise((resolve, reject) => server.once('error', reject).listen(0, '127.0.0.1', resolve));
  const selected = server.address().port;
  await new Promise(resolve => server.close(resolve));
  return selected;
}
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
async function main() {
  const build = spawnSync('cargo', ['build', '--locked', '--offline', '--manifest-path', 'backend-rust/Cargo.toml', '-p', 'astrion-headless'], { cwd: repository, encoding: 'utf8' });
  assert.equal(build.status, 0, build.stderr || 'Latest fixture binary could not be built');
  for (const firstChoice of ['skip', 'review']) await exercise(firstChoice);
}
async function exercise(firstChoice) {
  const root = fs.mkdtempSync(path.join(__dirname, 'ui-run-'));
  const project = path.join(root, 'project'), data = path.join(root, 'data'), config = path.join(root, 'config');
  for (const directory of [project, data, config]) fs.mkdirSync(directory);
  fs.writeFileSync(path.join(project, 'fixture-marker.txt'), 'Dream settings UI fixture');
  fs.writeFileSync(path.join(config, 'host_workspaces.json'), JSON.stringify({ auto_default_workspace: true, default_workspace_id: 'dream-ui-fixture', workspaces: [{ id: 'dream-ui-fixture', label: 'Dream UI fixture', path: project, is_default: true }] }));
  fs.writeFileSync(path.join(config, 'custom_models.json'), JSON.stringify({ models: [{ model_name: 'dream-ui-model', model_id: 'fixture-only', url: 'http://127.0.0.1:1', apikey: 'synthetic', api_protocol: 'chat_completions' }] }));
  const selected = await port(), origin = `http://127.0.0.1:${selected}`;
  const env = { ...process.env, ASTRION_IGNORE_DOTENV: '1', ASTRION_RESOURCE_ROOT: repository, DEPLOY_CONFIG_DIR: config, HOST_WORKSPACES_FILE: path.join(config, 'host_workspaces.json') };
  for (const key of ['ASTRION_DESKTOP_VERSION', 'ASTRION_DESKTOP_BROWSER_TOKEN_FD', 'ASTRION_DESKTOP_BRIDGE_PORT']) delete env[key];
  const log = fs.openSync(path.join(root, 'host.log'), 'w');
  const child = spawn(path.join(repository, 'backend-rust/target/debug/astrion-headless'), ['--web', '--workspace', project, '--data-dir', data, '--static-root', path.join(repository, 'static'), '--port', String(selected)], { cwd: repository, env, stdio: ['ignore', log, log] });
  fs.closeSync(log);
  let browser, page;
  const errors = [], diagnostics = [];
  fs.writeFileSync(path.join(root, 'process.json'), JSON.stringify({ pid: child.pid, origin }));
  try {
    let ready = false;
    for (let attempt = 0; attempt < 100; attempt++) {
      assert.equal(child.exitCode, null, `Fixture Host exited: ${fs.readFileSync(path.join(root, 'host.log'), 'utf8')}`);
      try { ready = (await fetch(`${origin}/api/csrf-token`)).ok; } catch { /* Await this test-owned process. */ }
      if (ready) break;
      await delay(100);
    }
    assert.ok(ready, 'Fixture Host did not become ready');
    browser = await chromium.launch({ headless: true, channel: 'chrome' });
    const context = await browser.newContext({ locale: 'zh-CN' });
    const csrf = await (await context.request.get(`${origin}/api/csrf-token`)).json();
    const login = await context.request.post(`${origin}/host-login`, { headers: { 'X-CSRF-Token': csrf.token }, data: {} });
    assert.equal(login.status(), 200);
    const identity = await (await context.request.get(`${origin}/api/host/file-attachments`, { headers: { 'X-Astrion-Workspace-Id': 'dream-ui-fixture' } })).json();
    assert.equal(fs.realpathSync(identity.directory), fs.realpathSync(project), 'Refusing to modify a Host outside this fixture');
    const state = async () => (await context.request.get(`${origin}/api/dream`)).json();
    assert.equal((await state()).settings.initialized, false);
    page = await context.newPage();
    page.on('pageerror', error => errors.push(error.message));
    page.on('console', message => { if (message.type() === 'error') diagnostics.push(message.text()); });
    page.on('requestfailed', request => diagnostics.push(`${request.url()}: ${request.failure()?.errorText}`));
    await page.goto(`${origin}/settings/dream`);
    const toggle = page.getByRole('switch', { name: '整理对话', exact: true });
    await expect(toggle).toHaveAttribute('aria-checked', 'false');
    const dialog = page.getByRole('dialog');
    await toggle.click(); await expect(dialog).toBeVisible();
    await expect(page.locator('#dream-lookback-days')).toHaveValue('7');
    await page.keyboard.press('Escape'); await expect(dialog).toBeHidden();
    assert.equal((await state()).settings.initialized, false);
    await toggle.click();
    if (firstChoice === 'review') await page.locator('#dream-lookback-days').fill('14');
    await dialog.getByRole('button', { name: firstChoice === 'review' ? '开始回顾' : '跳过历史', exact: true }).click();
    await expect(dialog).toBeHidden(); await expect(toggle).toHaveAttribute('aria-checked', 'true');
    assert.equal((await state()).settings.initial_lookback_days, firstChoice === 'review' ? 14 : 0);
    await expect(toggle).toBeEnabled(); await toggle.click();
    await expect(toggle).toHaveAttribute('aria-checked', 'false'); await expect(toggle).toBeEnabled(); await toggle.click();
    await expect(toggle).toHaveAttribute('aria-checked', 'true'); await expect(dialog).toBeHidden();
    await page.locator('#dream-nightly-time').fill('25:00'); await page.locator('#dream-nightly-time').press('Tab');
    await expect(page.getByRole('alert').first()).toBeVisible();
    await page.locator('#dream-nightly-time').fill('04:30'); await page.locator('#dream-nightly-time').press('Tab');
    await expect.poll(async () => (await state()).settings.nightly_time).toBe('04:30');
    for (const [label, key] of [['分组整理模型', 'group_model'], ['最终汇总模型', 'summary_model']]) {
      await page.getByRole('button', { name: label, exact: true }).click();
      await page.getByRole('dialog', { name: label, exact: true }).getByRole('option', { name: 'dream-ui-model', exact: true }).click();
      await expect.poll(async () => (await state()).settings[key]).toBe('dream-ui-model');
    }
    const chat = page.getByRole('switch', { name: 'Chat', exact: true });
    await chat.click(); await expect(chat).toHaveAttribute('aria-checked', 'false');
    await expect.poll(async () => (await state()).settings.excluded_sources.includes('chat')).toBe(true);
    const workspace = page.getByRole('switch', { name: 'Dream UI fixture', exact: true });
    await workspace.click(); await expect(workspace).toHaveAttribute('aria-checked', 'false');
    await page.reload(); await expect(page.getByRole('switch', { name: 'Chat', exact: true })).toHaveAttribute('aria-checked', 'false');
    await expect(page.getByRole('switch', { name: 'Dream UI fixture', exact: true })).toHaveAttribute('aria-checked', 'false');
    const themeEvidence = [];
    for (const theme of ['light', 'classic', 'dark']) {
      const freshToken = (await (await context.request.get(`${origin}/api/csrf-token`)).json()).token;
      const saved = await context.request.post(`${origin}/api/personalization`, { headers: { 'X-CSRF-Token': freshToken }, data: { theme } });
      assert.equal(saved.status(), 200); assert.equal((await saved.json()).success, true);
      await page.reload(); await expect(toggle).toHaveAttribute('aria-checked', 'true');
      await expect(page.locator('html')).toHaveAttribute('data-theme', theme);
      await expect(page.locator('body')).toHaveAttribute('data-theme', theme);
      themeEvidence.push(await page.evaluate(theme => ({ theme, panel: getComputedStyle(document.body).getPropertyValue('--surface-panel').trim(), background: getComputedStyle(document.body).backgroundColor }), theme));
      await page.screenshot({ path: path.join(root, `dream-${theme}.png`), fullPage: true });
    }
    assert.equal(new Set(themeEvidence.map(row => row.background)).size, 3);
    fs.writeFileSync(path.join(root, 'themes.json'), JSON.stringify(themeEvidence, null, 2));
    assert.deepEqual(errors, []);
    console.log(`Dream settings interactions passed. Evidence: ${path.relative(repository, root)}`);
  } catch (error) {
    fs.writeFileSync(path.join(root, 'failure.txt'), error.stack || String(error));
    fs.writeFileSync(path.join(root, 'browser-errors.json'), JSON.stringify({ errors, diagnostics, url: page?.url() }, null, 2));
    if (page && !page.isClosed()) {
      await page.locator('body').ariaSnapshot().then(text => fs.writeFileSync(path.join(root, 'page-snapshot.txt'), text)).catch(() => {});
      await page.screenshot({ path: path.join(root, 'failure.png'), fullPage: true }).catch(() => {});
    }
    throw error;
  } finally {
    if (browser) await browser.close().catch(error => console.error('Fixture browser cleanup:', error.message));
    if (child.exitCode === null) {
      try {
        const exited = new Promise(resolve => child.once('exit', resolve));
        child.kill('SIGTERM'); await Promise.race([exited, delay(5000)]);
        if (child.exitCode === null) child.kill('SIGKILL');
      } catch (error) { console.error(`Fixture Host cleanup pid=${child.pid}: ${error.message}`); }
    }
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
