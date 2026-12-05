#!/usr/bin/env node
/**
 * Real-UI acceptance for the remote-workspace default switch.
 *
 * The Host is an isolated real astrion-headless process serving the current
 * worktree's static/ directory.  This script only drives the real built Vue
 * application with Playwright; it does not mock the settings or tool-menu
 * components.  Conversation creation is a small authenticated page fetch so
 * the test can exercise the per-conversation override without a model call.
 */
import { chromium } from 'playwright';
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';

const [base, outDir] = process.argv.slice(2);
if (!base || !outDir) {
  console.error('usage: node ui_acceptance.mjs <base-url> <evidence-dir>');
  process.exit(2);
}
mkdirSync(outDir, { recursive: true });

const checks = [];
const consoleErrors = [];
const failedRequests = [];
const apiSnapshots = [];

function check(name, condition, detail = '') {
  const row = { name, status: condition ? 'pass' : 'fail', detail: String(detail || '') };
  checks.push(row);
  console.error(`[check] ${row.status.toUpperCase()} ${name}${row.detail ? ` — ${row.detail}` : ''}`);
  if (!condition) throw new Error(`${name}${row.detail ? `: ${row.detail}` : ''}`);
}

async function shot(page, name) {
  const file = path.join(outDir, name);
  await page.screenshot({ path: file, fullPage: true });
  return file;
}

async function getJson(page, route) {
  const result = await page.evaluate(async (url) => {
    const response = await fetch(url, { credentials: 'same-origin', cache: 'no-store' });
    return { status: response.status, body: await response.json() };
  }, route);
  apiSnapshots.push({ route, ...result });
  return result;
}

async function openToolMenu(page) {
  const opening = page.locator('.conversation-opening--content').first();
  if (await opening.count()) {
    await opening.waitFor({ state: 'hidden', timeout: 30000 });
  }
  const open = page.locator('[data-tutorial="quick-menu-open"]').first();
  await open.waitFor({ state: 'visible', timeout: 30000 });
  await open.click();
  const tools = page.locator('[data-submenu="tools"]').first();
  await tools.waitFor({ state: 'visible', timeout: 10000 });
  await tools.click();
  const row = page.locator('.quick-submenu .quick-menu__item').filter({ hasText: '远程工作区' }).first();
  await row.waitFor({ state: 'visible', timeout: 15000 });
  return row;
}

async function loginWithHttpFixture(context, page, base) {
  // The static login page is the Vue auth app, not the backend fallback page;
  // its button has no #submit id.  Use the same CSRF + /host-login exchange as
  // the HTTP fixtures, then let the browser context reuse the session cookie.
  await page.goto(`${base}/login`, { waitUntil: 'domcontentloaded' });
  const diagnostic = await page.evaluate(() => ({
    pathname: location.pathname,
    search: location.search,
    title: document.title,
    buttons: [...document.querySelectorAll('button')].map((button) => ({
      text: (button.textContent || '').trim().slice(0, 80),
      id: button.id,
      className: button.className,
      disabled: button.disabled,
      type: button.type
    })).slice(0, 20),
    inputs: [...document.querySelectorAll('input')].map((input) => ({
      id: input.id,
      type: input.type,
      name: input.name,
      disabled: input.disabled
    })).slice(0, 20)
  }));
  writeFileSync(path.join(outDir, 'login_diagnostics.json'), `${JSON.stringify(diagnostic, null, 2)}\n`);
  const headers = { origin: base, referer: `${base}/login` };
  const tokenResponse = await context.request.get(`${base}/api/csrf-token`, { headers });
  check('login csrf status', tokenResponse.status() === 200, String(tokenResponse.status()));
  const tokenBody = await tokenResponse.json();
  check('login csrf token present', Boolean(tokenBody.token));
  const loginResponse = await context.request.post(`${base}/host-login`, {
    headers: { ...headers, 'content-type': 'application/json', 'x-csrf-token': tokenBody.token },
    data: {}
  });
  const loginBody = await loginResponse.text();
  check('host-login status', loginResponse.status() === 200, `${loginResponse.status()} ${loginBody.slice(0, 300)}`);
  let parsedLogin = null;
  try { parsedLogin = JSON.parse(loginBody); } catch { /* keep raw text */ }
  check('host-login success', parsedLogin?.success === true, loginBody.slice(0, 300));
  const authenticatedResponse = await context.request.get(`${base}/api/tool-settings?workspace_id=default`, { headers });
  check('authenticated request after host-login', authenticatedResponse.status() === 200, `${authenticatedResponse.status()} ${(await authenticatedResponse.text()).slice(0, 300)}`);
  return { diagnostic, login: parsedLogin };
}

async function category(page, conversationId) {
  const suffix = conversationId
    ? `&conversation_id=${encodeURIComponent(conversationId)}`
    : '';
  const response = await getJson(page, `/api/tool-settings?workspace_id=default${suffix}`);
  check(`GET tool-settings ${conversationId ? 'conversation' : 'draft'} status`, response.status === 200, response.status);
  const row = (response.body.categories || []).find((item) => item.id === 'remote_workspace');
  check(`GET tool-settings ${conversationId ? 'conversation' : 'draft'} has remote_workspace`, Boolean(row), JSON.stringify(response.body).slice(0, 300));
  return row;
}

const browser = await chromium.launch({ channel: 'chrome', headless: true });
const context = await browser.newContext({ locale: 'zh-CN', viewport: { width: 1440, height: 960 } });
const page = await context.newPage();
page.on('console', (message) => {
  if (message.type() === 'error') consoleErrors.push(message.text());
});
page.on('pageerror', (error) => consoleErrors.push(String(error)));
page.on('response', (response) => {
  if (response.status() >= 400) failedRequests.push({ url: response.url(), status: response.status() });
});

let loginEvidence = null;
try {
  loginEvidence = await loginWithHttpFixture(context, page, base);
  await page.goto(`${base}/new`, { waitUntil: 'domcontentloaded' });
  await page.waitForSelector('[data-tutorial="quick-menu-open"]', { state: 'visible', timeout: 30000 });
  check('loopback login reached /new', new URL(page.url()).pathname === '/new' || new URL(page.url()).pathname === '/', page.url());

  await page.goto(`${base}/settings/tools`, { waitUntil: 'domcontentloaded' });
  await page.waitForSelector('.stg-shell', { timeout: 30000 });
  await page.waitForSelector('.stg-check-grid', { timeout: 30000 });
  const settingsRow = page.locator('.stg-check-grid .stg-toggle-row').filter({ hasText: '远程工作区' }).first();
  await settingsRow.waitFor({ state: 'visible', timeout: 30000 });
  const settingsCheckbox = settingsRow.locator('input[type="checkbox"]');
  check('settings remote_workspace initially off', !(await settingsCheckbox.isChecked()));
  await settingsRow.locator('.stg-row-title').click();
  await page.waitForFunction(() => {
    const rows = [...document.querySelectorAll('.stg-check-grid .stg-toggle-row')];
    const row = rows.find((item) => (item.textContent || '').includes('远程工作区'));
    return Boolean(row && row.querySelector('input[type="checkbox"]')?.checked);
  }, null, { timeout: 15000 });
  check('settings remote_workspace visibly on', await settingsCheckbox.isChecked());
  await page.waitForFunction(async () => {
    const response = await fetch('/api/personalization?workspace_id=default', { cache: 'no-store' });
    const data = await response.json();
    return Boolean(data.success && Array.isArray(data.data?.enabled_tool_categories)
      && data.data.enabled_tool_categories.includes('remote_workspace'));
  }, null, { timeout: 20000 });
  const personalization = await getJson(page, '/api/personalization?workspace_id=default');
  check('settings API persisted enabled_tool_categories',
    personalization.body.data.enabled_tool_categories.includes('remote_workspace'),
    JSON.stringify(personalization.body.data.enabled_tool_categories));
  await shot(page, '01-settings-enabled.png');

  await page.goto(`${base}/new`, { waitUntil: 'domcontentloaded' });
  let newRow = await openToolMenu(page);
  check('new conversation draft menu remote_workspace on',
    (await newRow.getAttribute('aria-pressed')) === 'true',
    `aria-pressed=${await newRow.getAttribute('aria-pressed')}`);
  await shot(page, '02-new-draft-tool-menu-on.png');

  const creation = await page.evaluate(async () => {
    const settings = {
      model_key: 'ui-default',
      run_mode: 'fast',
      thinking_mode: false,
      reasoning_effort: null,
      work_mode: 'execute',
      permission_mode: 'approval',
      execution_mode: 'sandbox',
      network_permission: 'restricted',
      browser_tools: null
    };
    const response = await fetch('/api/conversations?workspace_id=default', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ settings })
    });
    let body = null;
    try { body = await response.json(); } catch { body = null; }
    return { status: response.status, body };
  });
  check('conversation creation accepted', creation.status === 201, `${creation.status} ${JSON.stringify(creation.body).slice(0, 300)}`);
  let conversationId = creation.body?.conversation_id || creation.body?.data?.conversation_id || '';
  if (!conversationId) {
    const listing = await getJson(page, '/api/conversations?workspace_id=default&limit=1');
    conversationId = listing.body?.data?.conversations?.[0]?.id || '';
  }
  check('conversation id present', Boolean(conversationId), conversationId);

  await page.goto(`${base}/${conversationId.replace(/^conv_/, '')}`, { waitUntil: 'domcontentloaded' });
  let conversationRow = await openToolMenu(page);
  check('new conversation tool menu inherits global on',
    (await conversationRow.getAttribute('aria-pressed')) === 'true',
    `aria-pressed=${await conversationRow.getAttribute('aria-pressed')}`);
  const inherited = await category(page, conversationId);
  check('new conversation API inherits global on', inherited.enabled === true, JSON.stringify(inherited));
  await shot(page, '03-conversation-inherited-on.png');

  await conversationRow.click();
  await page.waitForFunction(async (id) => {
    const response = await fetch(`/api/tool-settings?workspace_id=default&conversation_id=${encodeURIComponent(id)}`, { cache: 'no-store' });
    const data = await response.json();
    return Boolean(data.success && data.categories?.find((item) => item.id === 'remote_workspace')?.enabled === false);
  }, conversationId, { timeout: 20000 });
  conversationRow = page.locator('.quick-submenu .quick-menu__item').filter({ hasText: '远程工作区' }).first();
  check('conversation explicitly closed',
    (await conversationRow.getAttribute('aria-pressed')) === 'false',
    `aria-pressed=${await conversationRow.getAttribute('aria-pressed')}`);
  const explicit = await category(page, conversationId);
  check('conversation explicit off persisted', explicit.enabled === false, JSON.stringify(explicit));
  const draftAfter = await category(page, null);
  check('draft global default still on', draftAfter.enabled === true, JSON.stringify(draftAfter));
  await shot(page, '04-conversation-explicit-off.png');

  await page.reload({ waitUntil: 'domcontentloaded' });
  conversationRow = await openToolMenu(page);
  check('conversation explicit off retained after reload',
    (await conversationRow.getAttribute('aria-pressed')) === 'false',
    `aria-pressed=${await conversationRow.getAttribute('aria-pressed')}`);
  const reloaded = await category(page, conversationId);
  check('conversation API off after reload', reloaded.enabled === false, JSON.stringify(reloaded));
  await shot(page, '05-after-reload-retained-off.png');

  check('no static 404s', !failedRequests.some((item) => item.status === 404 && item.url.includes('/static/')), JSON.stringify(failedRequests.slice(0, 5)));
  check('no page errors', consoleErrors.length === 0, JSON.stringify(consoleErrors.slice(0, 5)));

  const result = {
    base,
    conversation_id: conversationId,
    checks,
    loginEvidence,
    apiSnapshots,
    consoleErrors,
    failedRequests,
    screenshots: [
      '01-settings-enabled.png',
      '02-new-draft-tool-menu-on.png',
      '03-conversation-inherited-on.png',
      '04-conversation-explicit-off.png',
      '05-after-reload-retained-off.png'
    ]
  };
  writeFileSync(path.join(outDir, 'ui_result.json'), `${JSON.stringify(result, null, 2)}\n`);
  console.log(`RESULT=PASS checks=${checks.length} conversation=${conversationId}`);
} catch (error) {
  const failure = {
    error: String(error),
    url: page.url(),
    pathname: new URL(page.url()).pathname,
    buttons: await page.evaluate(() => [...document.querySelectorAll('button')].map((button) => ({
      text: (button.textContent || '').trim().slice(0, 80),
      id: button.id,
      className: button.className,
      disabled: button.disabled
    })).slice(0, 30)).catch(() => []),
    checks,
    loginEvidence,
    apiSnapshots,
    consoleErrors,
    failedRequests
  };
  writeFileSync(path.join(outDir, 'failure.json'), `${JSON.stringify(failure, null, 2)}\n`);
  throw error;
} finally {
  await browser.close();
}
