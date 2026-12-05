#!/usr/bin/env node
/**
 * Browser acceptance for the two sidebar workspace-sharing entry points and
 * the remembered-grant list.
 *
 * The page is a local Vite fixture that mounts the real ConversationSidebar and
 * RemoteDeviceSettings components. Playwright intercepts every /api request and
 * uses only synthetic workspace IDs, names, grants, and responses. No real
 * account, Relay, device, or Host is used.
 */
import { chromium } from 'playwright';
import { createServer } from 'vite';
import vue from '@vitejs/plugin-vue';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import { writeFileSync, mkdirSync } from 'node:fs';

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '../..');
const src = path.join(repo, 'static/src');
const outDir = path.join(here, 'artifacts');
mkdirSync(outDir, { recursive: true });

const startedAt = Date.now();
const checks = [];
const requests = [];
const externalRequests = [];
const consoleErrors = [];
const evidence = {
  fixture: 'test/2026-12-02_AstrionRemote_04_share_grants/index.html',
  scope: 'real ConversationSidebar + real RemoteDeviceSettings; synthetic /api only',
  started_at: new Date().toISOString()
};

const state = {
  shares: new Map([
    ['ws-sidebar', { enabled: false, path: '/fixture/ws-sidebar' }],
    ['ws-switcher', { enabled: false, path: '/fixture/ws-switcher' }],
    ['ws-third', { enabled: false, path: '/fixture/ws-third' }]
  ]),
  sharingGetFailures: new Map([['ws-sidebar', 1]]),
  deviceGetFailures: 1,
  deleteFailures: new Set(['grant-a']),
  grants: [
    { id: 'grant-a', source: 'Alice', device_name: 'Phone A', workspace_name: 'alpha' },
    { id: 'grant-b', source: 'Bob', device_name: 'Tablet B', workspace_name: 'beta' }
  ]
};

function snapshot() {
  return {
    success: true,
    device: null,
    online: false,
    policy: { allow_direct: false, allow_single_full_access: false },
    grants: state.grants.map((grant) => ({ ...grant }))
  };
}

function check(name, condition, detail = '') {
  const entry = { name, status: condition ? 'pass' : 'fail', detail };
  checks.push(entry);
  console.error(`[check] ${entry.status.toUpperCase()} ${name}${detail ? ` — ${detail}` : ''}`);
  if (!condition) throw new Error(`${name}${detail ? `: ${detail}` : ''}`);
  return entry;
}

function json(route, status, payload, log) {
  if (log) log.status = status;
  return route.fulfill({
    status,
    contentType: 'application/json; charset=utf-8',
    body: JSON.stringify(payload)
  });
}

async function installRoutes(context, baseOrigin) {
  await context.route('**/*', async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    if (!url.pathname.startsWith('/api/')) {
      if (url.origin === baseOrigin) return route.continue();
      externalRequests.push({ url: request.url(), resourceType: request.resourceType() });
      return route.abort('blockedbyclient');
    }

    let body = null;
    try {
      body = request.postDataJSON();
    } catch {
      body = null;
    }
    const log = {
      method: request.method(),
      path: url.pathname,
      query: url.search,
      body,
      status: null
    };
    requests.push(log);

    if (url.pathname === '/api/session-status') {
      return json(route, 200, { success: true, session: { username: 'fixture-user' } }, log);
    }

    if (url.pathname === '/api/remote/device' && request.method() === 'GET') {
      if (state.deviceGetFailures > 0) {
        state.deviceGetFailures -= 1;
        return json(route, 503, { success: false, error: 'synthetic settings read failure' }, log);
      }
      return json(route, 200, snapshot(), log);
    }

    const sharing = url.pathname.match(/^\/api\/remote\/workspaces\/([^/]+)\/sharing$/);
    if (sharing) {
      const id = decodeURIComponent(sharing[1]);
      const current = state.shares.get(id);
      if (!current) return json(route, 404, { success: false, error: 'unknown fixture workspace' }, log);
      if (request.method() === 'GET') {
        const failures = state.sharingGetFailures.get(id) || 0;
        if (failures > 0) {
          state.sharingGetFailures.set(id, failures - 1);
          return json(route, 503, { success: false, error: 'synthetic sharing read failure' }, log);
        }
        return json(route, 200, { success: true, enabled: current.enabled, path: current.path }, log);
      }
      if (request.method() === 'PUT') {
        if (!body || body.path !== current.path || typeof body.enabled !== 'boolean') {
          return json(route, 400, { success: false, error: 'invalid sharing request' }, log);
        }
        current.enabled = body.enabled;
        return json(route, 200, { success: true, enabled: current.enabled }, log);
      }
      return json(route, 405, { success: false, error: 'method not allowed' }, log);
    }

    const grant = url.pathname.match(/^\/api\/remote\/device\/grants\/([^/]+)$/);
    if (grant && request.method() === 'DELETE') {
      const id = decodeURIComponent(grant[1]);
      if (state.deleteFailures.delete(id)) {
        return json(route, 500, { success: false, error: 'synthetic grant revoke failure' }, log);
      }
      const index = state.grants.findIndex((item) => item.id === id);
      if (index < 0) return json(route, 404, { success: false, error: 'grant not found' }, log);
      state.grants.splice(index, 1);
      return json(route, 200, snapshot(), log);
    }

    return json(route, 404, { success: false, error: 'fixture has no such endpoint' }, log);
  });
}

async function launchServer() {
  const server = await createServer({
    root: here,
    configFile: false,
    plugins: [vue()],
    resolve: { alias: { '@': src } },
    server: {
      host: '127.0.0.1',
      port: 0,
      strictPort: false,
      fs: { allow: [repo] }
    },
    appType: 'spa',
    logLevel: 'error'
  });
  await server.listen();
  const url = server.resolvedUrls?.local?.[0];
  if (!url) throw new Error('Vite fixture server did not expose a local URL');
  return { server, baseUrl: url };
}

async function workspaceGroup(page, label) {
  const locator = page.locator('.workspace-group').filter({ hasText: label }).first();
  await locator.waitFor({ state: 'visible', timeout: 15000 });
  return locator;
}

async function openSidebarWorkspaceMenu(page, label) {
  const group = await workspaceGroup(page, label);
  await group.locator('.workspace-group-header').hover();
  await group.locator('.workspace-more-btn').click();
  const menu = group.locator('.workspace-actions-menu.open');
  await menu.waitFor({ state: 'visible', timeout: 5000 });
  return { group, menu };
}

async function closeSidebarWorkspaceMenu(group) {
  await group.locator('.workspace-group-header').hover();
  await group.locator('.workspace-more-btn').click();
}

async function openWorkspaceSwitcher(page) {
  await page.locator('.workspace-entry-btn').click();
  const switcher = page.locator('.ws-switcher');
  await switcher.waitFor({ state: 'visible', timeout: 5000 });
  return switcher;
}

async function openSwitcherMenu(page, switcher, workspaceId) {
  const row = switcher.locator(`.ws-row[data-ws-id="${workspaceId}"]`);
  await row.waitFor({ state: 'visible', timeout: 5000 });
  await row.hover();
  await row.locator('.ws-more').click();
  const menu = page.locator('.ws-menu-floating');
  await menu.waitFor({ state: 'visible', timeout: 5000 });
  return { row, menu };
}

async function closeSwitcher(page, switcher) {
  if (await page.locator('.ws-menu-floating').count()) {
    await page.keyboard.press('Escape');
    await page.locator('.ws-menu-floating').waitFor({ state: 'detached', timeout: 2000 });
  }
  if (await switcher.isVisible().catch(() => false)) {
    await page.keyboard.press('Escape');
    await switcher.waitFor({ state: 'detached', timeout: 2000 });
  }
}

async function screenshot(page, name) {
  const file = path.join(outDir, name);
  await page.screenshot({ path: file, fullPage: true });
  console.error(`[screenshot] ${path.relative(repo, file)}`);
  return file;
}

async function main() {
  const { server, baseUrl } = await launchServer();
  const baseOrigin = new URL(baseUrl).origin;
  const launchOptions = { headless: true };
  if (process.env.FIXTURE_CHROMIUM) launchOptions.executablePath = process.env.FIXTURE_CHROMIUM;
  const browser = await chromium.launch(launchOptions);
  const context = await browser.newContext({
    viewport: { width: 1440, height: 1000 },
    locale: 'zh-CN',
    serviceWorkers: 'block'
  });
  await installRoutes(context, baseOrigin);
  const page = await context.newPage();
  page.on('console', (message) => {
    if (message.type() === 'error') consoleErrors.push(message.text());
  });
  page.on('pageerror', (error) => consoleErrors.push(`pageerror: ${error.message}`));

  try {
    await page.goto(baseUrl, { waitUntil: 'domcontentloaded', timeout: 60000 });
    await page.locator('.conversation-sidebar').waitFor({ state: 'visible', timeout: 30000 });

    // The settings component must expose its retry affordance on the first
    // synthetic GET failure. We click it later, after exercising the sidebar.
    const settings = page.locator('[data-testid="settings-pane"]');
    const settingsRetry = settings.locator('.remote-error button');
    await settingsRetry.waitFor({ state: 'visible', timeout: 10000 });
    check(
      'settings initial failure exposes retry',
      (await settings.locator('.remote-error').innerText()).includes('synthetic settings read failure')
    );
    await screenshot(page, '01-settings-initial-failure.png');

    // Entry 1: the workspace group “more” menu inside ConversationSidebar.
    let { group, menu } = await openSidebarWorkspaceMenu(page, '侧边栏工作区');
    const sidebarRetry = menu.getByRole('button', { name: '重试' });
    await sidebarRetry.waitFor({ state: 'visible', timeout: 5000 });
    check('sidebar entry exposes retry after GET failure', true);
    await screenshot(page, '02-sidebar-entry-failure.png');
    await sidebarRetry.click();
    const sidebarShare = menu.getByRole('button', { name: '设置为远程工作区' });
    await sidebarShare.waitFor({ state: 'visible', timeout: 5000 });
    check('sidebar entry loads status after retry', true);
    const sidebarToast = await page.evaluate(() =>
      (window.__fixture?.ui?.toastQueue || []).map((item) => item.message)
    );
    check(
      'sidebar GET failure is surfaced as a toast',
      sidebarToast.some((message) => String(message).includes('synthetic sharing read failure')),
      JSON.stringify(sidebarToast)
    );

    await sidebarShare.click();
    await page.waitForFunction(() => !document.querySelector('.workspace-actions-menu.open'));
    check('sidebar share toggles workspace on', state.shares.get('ws-sidebar').enabled === true);
    check(
      'sidebar share calls CSRF priming once',
      (await page.evaluate(() => window.__fixture.csrfCalls)) >= 1
    );

    // Reopen the same sidebar entry; it must fetch and show the new state.
    ({ group, menu } = await openSidebarWorkspaceMenu(page, '侧边栏工作区'));
    await menu.getByRole('button', { name: '关闭远程工作区' }).waitFor({ timeout: 5000 });
    check('sidebar menu reopen reflects shared state', true);
    await screenshot(page, '03-sidebar-reopen-shared.png');
    await closeSidebarWorkspaceMenu(group);

    // Entry 2: the embedded WorkspaceSwitcher opened by the sidebar workspace
    // button. It must see the state written by entry 1.
    let switcher = await openWorkspaceSwitcher(page);
    let switcherMenu = await openSwitcherMenu(page, switcher, 'ws-sidebar');
    await switcherMenu.menu.getByRole('button', { name: '关闭远程工作区' }).waitFor({ timeout: 5000 });
    check('workspace switcher reflects sidebar share state', true);
    await screenshot(page, '04-switcher-reflects-sidebar-share.png');

    // Switch the submenu to a second workspace and share it from entry 2.
    await page.keyboard.press('Escape');
    await page.locator('.ws-menu-floating').waitFor({ state: 'detached', timeout: 2000 });
    switcherMenu = await openSwitcherMenu(page, switcher, 'ws-switcher');
    const switcherShare = switcherMenu.menu.getByRole('button', { name: '设置为远程工作区' });
    await switcherShare.waitFor({ timeout: 5000 });
    await switcherShare.click();
    await page.locator('.ws-menu-floating').waitFor({ state: 'detached', timeout: 5000 });
    check(
      'workspace switcher shares its own workspace',
      state.shares.get('ws-switcher').enabled === true
    );

    // Reopen entry 2 on the same row, then unshare ws-sidebar from it.
    switcherMenu = await openSwitcherMenu(page, switcher, 'ws-switcher');
    await switcherMenu.menu.getByRole('button', { name: '关闭远程工作区' }).waitFor({ timeout: 5000 });
    check('workspace switcher reopen reflects its shared state', true);
    await page.keyboard.press('Escape');
    await page.locator('.ws-menu-floating').waitFor({ state: 'detached', timeout: 2000 });

    switcherMenu = await openSwitcherMenu(page, switcher, 'ws-sidebar');
    const switcherUnshare = switcherMenu.menu.getByRole('button', { name: '关闭远程工作区' });
    await switcherUnshare.waitFor({ timeout: 5000 });
    await switcherUnshare.click();
    await page.locator('.ws-menu-floating').waitFor({ state: 'detached', timeout: 5000 });
    check(
      'workspace switcher can unshare a workspace shared from entry 1',
      state.shares.get('ws-sidebar').enabled === false
    );
    await closeSwitcher(page, switcher);

    // Reopen entry 1 after entry 2 wrote false. This proves both entry points
    // read the same server-side state rather than local component state.
    ({ group, menu } = await openSidebarWorkspaceMenu(page, '侧边栏工作区'));
    await menu.getByRole('button', { name: '设置为远程工作区' }).waitFor({ timeout: 5000 });
    check('sidebar entry reflects unshare done from workspace switcher', true);
    await screenshot(page, '05-sidebar-reflects-switcher-unshare.png');
    await closeSidebarWorkspaceMenu(group);

    // Remembered grants: retry the failed settings read, then delete one of two.
    await settingsRetry.click();
    const grantAlice = settings.locator('.stg-action-row').filter({ hasText: 'Alice → Phone A / alpha' });
    const grantBob = settings.locator('.stg-action-row').filter({ hasText: 'Bob → Tablet B / beta' });
    await grantAlice.waitFor({ state: 'visible', timeout: 5000 });
    await grantBob.waitFor({ state: 'visible', timeout: 5000 });
    check('settings retry loads both remembered grants', state.grants.length === 2);
    await screenshot(page, '06-settings-grants-loaded.png');

    const aliceRevoke = grantAlice.getByRole('button', { name: '撤销授权' });
    await aliceRevoke.click();
    await settings.locator('.remote-error').waitFor({ state: 'visible', timeout: 5000 });
    check(
      'failed grant revoke is surfaced',
      (await settings.locator('.remote-error').innerText()).includes('synthetic grant revoke failure')
    );
    check(
      'failed grant revoke keeps both rows',
      (await grantAlice.count()) === 1 && (await grantBob.count()) === 1 && state.grants.length === 2
    );
    await screenshot(page, '07-grant-revoke-failure-keeps-both.png');

    await aliceRevoke.click();
    await grantAlice.waitFor({ state: 'detached', timeout: 5000 });
    await grantBob.waitFor({ state: 'visible', timeout: 5000 });
    check(
      'retry after failed grant revoke removes only the selected grant',
      state.grants.length === 1 && state.grants[0].id === 'grant-b'
    );
    await screenshot(page, '08-grant-one-deleted.png');

    const deleteLogs = requests.filter(
      (item) => item.method === 'DELETE' && item.path.startsWith('/api/remote/device/grants/')
    );
    check(
      'grant deletion targets only the selected id',
      deleteLogs.length === 2 &&
        deleteLogs.every((item) => item.path === '/api/remote/device/grants/grant-a') &&
        deleteLogs[0].status === 500 &&
        deleteLogs[1].status === 200
    );

    // Reopen the page. The fixture server still has the one remaining grant;
    // both workspace states were written by the UI and must survive remount.
    await page.reload({ waitUntil: 'domcontentloaded', timeout: 30000 });
    await page.locator('.conversation-sidebar').waitFor({ state: 'visible', timeout: 30000 });
    const settingsAfterReload = page.locator('[data-testid="settings-pane"]');
    const bobAfterReload = settingsAfterReload
      .locator('.stg-action-row')
      .filter({ hasText: 'Bob → Tablet B / beta' });
    await bobAfterReload.waitFor({ state: 'visible', timeout: 5000 });
    check(
      'settings reopen keeps only the remaining grant',
      (await settingsAfterReload.locator('.stg-action-row').filter({ hasText: 'Alice → Phone A / alpha' }).count()) === 0 &&
        (await bobAfterReload.count()) === 1
    );

    ({ group, menu } = await openSidebarWorkspaceMenu(page, '侧边栏工作区'));
    await menu.getByRole('button', { name: '设置为远程工作区' }).waitFor({ timeout: 5000 });
    check('sidebar share state survives page reload', true);
    await closeSidebarWorkspaceMenu(group);

    switcher = await openWorkspaceSwitcher(page);
    switcherMenu = await openSwitcherMenu(page, switcher, 'ws-switcher');
    await switcherMenu.menu.getByRole('button', { name: '关闭远程工作区' }).waitFor({ timeout: 5000 });
    check('workspace switcher share state survives page reload', true);
    await screenshot(page, '09-reopened-final-state.png');
    await closeSwitcher(page, switcher);

    evidence.checks = checks;
    evidence.requests = requests;
    evidence.external_requests = externalRequests;
    evidence.console_errors = consoleErrors;
    evidence.final_state = {
      shares: Object.fromEntries(state.shares),
      grants: state.grants
    };
    evidence.duration_ms = Date.now() - startedAt;
    evidence.status = checks.every((check) => check.status === 'pass') ? 'pass' : 'fail';
    writeFileSync(path.join(outDir, 'evidence.json'), JSON.stringify(evidence, null, 2));
    console.log(JSON.stringify(evidence, null, 2));
  } catch (error) {
    evidence.checks = checks;
    evidence.requests = requests;
    evidence.external_requests = externalRequests;
    evidence.console_errors = consoleErrors;
    evidence.final_state = {
      shares: Object.fromEntries(state.shares),
      grants: state.grants
    };
    evidence.duration_ms = Date.now() - startedAt;
    evidence.status = 'fail';
    evidence.error = error instanceof Error ? error.stack || error.message : String(error);
    writeFileSync(path.join(outDir, 'evidence.json'), JSON.stringify(evidence, null, 2));
    console.error(`[FAIL] ${evidence.error}`);
    process.exitCode = 1;
  } finally {
    await context.close().catch(() => {});
    await browser.close().catch(() => {});
    await server.close().catch(() => {});
  }
}

await main();
