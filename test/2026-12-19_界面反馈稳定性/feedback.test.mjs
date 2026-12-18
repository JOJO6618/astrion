// node --test test/2026-12-19_界面反馈稳定性/feedback.test.mjs
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';
import vue from '@vitejs/plugin-vue';
import { chromium, expect } from 'playwright/test';

let browser, js, css;
before(async () => {
  const bundles = await build({
    configFile: false,
    publicDir: false,
    logLevel: 'error',
    plugins: [
      vue(),
      {
        name: 'omit-gpu-actor',
        enforce: 'pre',
        resolveId(id) {
          if (id.endsWith('/AstaActor.vue')) return '\0test-actor';
        },
        load(id) {
          if (id === '\0test-actor') return 'export default { render: () => null };';
        }
      }
    ],
    resolve: { alias: { '@': resolve('static/src') } },
    define: { 'process.env.NODE_ENV': '"production"' },
    build: {
      write: false,
      minify: false,
      lib: {
        entry: fileURLToPath(new URL('fixture.ts', import.meta.url)),
        formats: ['iife'],
        name: 'Feedback'
      }
    }
  });
  const { output } = Array.isArray(bundles) ? bundles[0] : bundles;
  js = output.find((x) => x.type === 'chunk').code;
  css = output.find((x) => x.fileName.endsWith('.css')).source;
  browser = await chromium.launch();
});
after(() => browser?.close());

async function mount(t, width, hash = '', initialError = '') {
  const page = await browser.newPage({ viewport: { width, height: 740 } });
  const errors = [];
  page.on('console', (msg) => {
    if (msg.type() === 'error') console.warn(msg.text().slice(0, 200));
  });
  page.on('pageerror', (err) => errors.push(err.message));
  t.after(async () => {
    await page.close();
    assert.deepEqual(errors, []);
  });
  page.setDefaultTimeout(3500);
  const state = {
    fallback: hash === '#codex' ? 'cache' : null,
    skipped: false,
    attempts: 0,
    enabled: false,
    error: initialError,
    catalogFailure: false,
    count: 12,
    polls: 0
  };
  await page.route('**/*', (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path === '/')
      return route.fulfill({
        contentType: 'text/html',
        body: '<!doctype html><style>:root{--app-viewport:100dvh}</style><div id="app"></div>'
      });
    let json = { success: true, data: {}, items: [] };
    if (path === '/api/asta') {
      state.polls++;
      json = {
        settings: { enabled: true, appearance: {}, free_pokes: true },
        welcomed: true,
        workspace_id: 'ws',
        conversation_id: 'mock',
        task_id: null,
        revision: 1,
        error: state.error
      };
    }
    if (path === '/api/asta/activity') return route.fulfill({ status: 204 });
    if (path.startsWith('/api/asta/')) json = { messages: [], revision: 1 };
    if (path === '/api/asta/cards/demo') {
      state.polls++;
      json = { plan: { definition: { name: 'test', revision: 1, enabled: state.enabled } } };
    }
    if (path === '/api/asta/cards/demo/enable') {
      state.attempts++;
      if (state.error) json = { success: false, error: state.error };
      else state.enabled = true;
    }
    if (path.endsWith('/catalog'))
      json = state.catalogFailure
        ? { success: false, error: 'directory' }
        : {
            success: true,
            catalog: ['first', 'second'].map((id, i) => ({
              id,
              name: id,
              connected: true,
              auth: !i && hash === '#codex' ? 'codex_oauth' : 'api_key',
              models_sync_fallback: i ? null : state.fallback,
              entry_kind: 'connection',
              models_count: state.count,
              models_error: i ? '' : state.error
            }))
          };
    if (path.endsWith('/refresh'))
      json = { success: !state.error, models_error: state.error, models_count: state.count };
    if (path.endsWith('/refresh-all')) {
      state.attempts++;
      if (state.skipped) json = { success: true, skipped: true, reason: 'throttled' };
      else
        json.results = [
          {
            id: 'first',
            kind: hash === '#codex' ? 'codex' : 'provider',
            success: true,
            error: state.error
          }
        ];
    }
    if (path.endsWith('/inspect'))
      json.data =
        route.request().postDataJSON().path === '/valid'
          ? { valid: true, branch: 'branch' }
          : { valid: false, error: 'x'.repeat(2000) };
    return route.fulfill({ json });
  });
  await page.goto('https://fixture.invalid/' + hash);
  await page.addStyleTag({ content: css });
  if (hash === '#card') await page.clock.install();
  await page.addScriptTag({ content: js });
  await page
    .locator(
      hash === '#asta' ? '.asta-compose-shell' : hash === '#card' ? '.asta-card' : '.providers-row'
    )
    .first()
    .waitFor()
    .catch(async (err) => {
      console.warn(
        'Mount failed',
        hash,
        state.polls,
        (await page.locator('body').innerText()).slice(0, 220)
      );
      throw err;
    });
  return { page, state };
}

for (const width of [760, 390])
  test(`provider refresh and menu hit targets at ${width}px`, async (t) => {
    const { page, state } = await mount(t, width);
    const row = page.locator('.providers-row').first();
    const flag = row.locator('.ui-error-indicator');
    const menu = row.locator('.ui-icon-button');
    const geometry = () =>
      page.locator('.providers-row, .providers-row .ui-icon-button').evaluateAll((nodes) =>
        nodes.map((node) => {
          const { x, y, width, height } = node.getBoundingClientRect();
          return [x, y, width, height];
        })
      );
    const baseline = await geometry();
    state.error = 'x'.repeat(2000);
    await menu.click();
    await page.getByText('刷新模型', { exact: true }).click();
    await expect(page.locator('.app-toast')).toHaveCount(1);
    await expect(flag).toHaveCount(0);
    await page.locator('.app-toast button').click();
    await expect(flag).toBeVisible();
    await expect(row).toContainText('12 个模型可用');
    assert.deepEqual(await geometry(), baseline);
    await menu.click();
    await expect(page.locator('.ui-menu-item').first()).toBeVisible();
    await page.keyboard.press('Escape');
    await flag.hover();
    const pop = page.locator('.ui-popover:has(.ui-error-detail)');
    await expect(pop).toBeVisible();
    const offset = await pop.evaluate((el) => el.style.getPropertyValue('--ui-popover-x'));
    assert.equal(offset, width === 760 ? '-6px' : '0px');
    await pop.locator('.ui-error-message').hover();
    await page.waitForTimeout(350);
    await expect(pop).toBeVisible();
    await flag.click();
    await page.mouse.move(10, 600);
    await page.waitForTimeout(350);
    await expect(pop).toBeVisible();
    await expect(pop.locator('.ui-error-message')).toHaveText(state.error);
    await page.keyboard.press('Escape');
    await expect(pop).toHaveCount(0);
    state.catalogFailure = true;
    await page.evaluate(() => window.providers.fetchCatalog(true));
    assert.deepEqual(await geometry(), baseline);
    state.catalogFailure = false;
    state.error = '';
    state.count = 15;
    await page.evaluate(() =>
      window.providers.refreshProvider(window.providers.connectedEntries[0])
    );
    await expect(flag).toHaveCount(0);
    await expect(row).toContainText('15 个模型可用');
  });

test('stored failure, left-facing keyboard card and automatic recovery', async (t) => {
  const { page, state } = await mount(t, 900, '', 'failed');
  await expect(page.locator('.app-toast')).toHaveCount(0);
  const edge = page.locator('#edge button');
  await edge.press('Enter');
  const pop = page.locator('.ui-popover');
  await expect(pop).toBeVisible();
  assert.equal(await pop.evaluate((el) => el.style.getPropertyValue('--ui-popover-x')), '6px');
  await page.keyboard.press('Escape');
  await expect(edge).toBeFocused();
  state.error = '';
  await page.clock.install();
  await page.evaluate(() => window.startModelCatalogAutoRefresh());
  await page.clock.fastForward(5100);
  await expect(page.locator('.providers-row .ui-error-indicator')).toHaveCount(0);
});

test('path mode expands once and validation leaves the action row in place', async (t) => {
  const { page } = await mount(t, 720, '#tree');
  const actions = page.locator('.ui-dialog-actions');
  await expect(actions).toBeVisible();
  await page.waitForTimeout(350);
  const initial = await actions.boundingBox();
  await page.locator('#worktree-form .ui-select-trigger').click();
  await page.getByText('输入工作树路径', { exact: true }).click();
  const input = page.locator('#worktree-path-input');
  await expect(input).toBeVisible();
  const expanded = await actions.boundingBox();
  assert.ok(expanded.y > initial.y);
  await input.fill('/invalid');
  await expect(page.locator('.worktree-path .ui-error-indicator')).toBeVisible();
  assert.deepEqual(await actions.boundingBox(), expanded);
  await input.fill('/valid');
  await expect(page.locator('.worktree-path-result')).toContainText('branch');
  assert.deepEqual(await actions.boundingBox(), expanded);
});

test('software version survives checking and failed updates', async (t) => {
  const { page } = await mount(t, 760);
  await page.evaluate(() =>
    window.updates.$patch({
      dialogOpen: true,
      result: { current_version: '1.2.3', update_available: false }
    })
  );
  const version = page.locator('.update-version-value');
  await expect(version).toContainText('1.2.3');
  await page.evaluate(() => {
    window.updates.checking = true;
  });
  await expect(version).toContainText('1.2.3');
  await page.evaluate(() => window.updates.$patch({ checking: false, checkError: 'offline' }));
  await expect(version).toContainText('1.2.3');
  await expect(page.locator('.app-toast')).toHaveCount(1);
  await page.locator('.app-toast button').click();
  await expect(version.locator('.ui-error-indicator')).toBeVisible();
});

test('Asta reports one toast across repeated polls and preserves the draft and footer', async (t) => {
  const { page, state } = await mount(t, 780, '#asta');
  const input = page.locator('.asta-footer textarea');
  await input.fill('unfinished draft');
  await page.waitForTimeout(150);
  const footer = page.locator('.asta-footer');
  const before = await footer.boundingBox();
  state.error = 'model failure';
  const toast = page.locator('.app-toast').filter({ hasText: 'model failure' });
  await expect(toast).toHaveCount(1);
  await toast.locator('button').click();
  const polls = state.polls;
  await expect.poll(() => state.polls).toBeGreaterThan(polls + 1);
  await expect(toast).toHaveCount(0);
  await expect(footer).not.toContainText('model failure');
  await expect(input).toHaveValue('unfinished draft');
  await expect(input).toBeFocused();
  assert.deepEqual(await footer.boundingBox(), before);
});

test('fallback, repeated failures, timeout and explicit recovery', async (t) => {
  const { page, state } = await mount(t, 760);
  const flag = page.locator('.providers-row .ui-error-indicator');
  await page.clock.install();
  state.error = 'upstream fallback';
  await page.evaluate(() => window.startModelCatalogAutoRefresh());
  await page.clock.fastForward(5100);
  await expect(page.locator('.app-toast')).toHaveCount(1);
  await page.clock.fastForward(4500);
  await expect(flag).toHaveCount(1);
  await page.evaluate(() => window.providers.fetchCatalog(true));
  assert.equal(await page.evaluate(() => window.ui.toastQueue.length), 0);
  await flag.click();
  state.error = '';
  await page.locator('.ui-error-detail button').click();
  await expect(flag).toHaveCount(0);
});

test('Codex restores the account warning, skips a throttled refresh and recovers on the next sync', async (t) => {
  const { page, state } = await mount(t, 760, '#codex');
  const flag = page.locator('.providers-row .ui-error-indicator');
  await expect(flag).toHaveCount(1);
  await expect(page.locator('.app-toast')).toHaveCount(0);
  await flag.click();
  await expect(page.locator('.ui-error-message')).toContainText('已保留上次同步的模型列表');
  await page.mouse.click(10, 690);
  await expect(page.locator('.ui-error-message')).toHaveCount(0);
  state.skipped = true;
  await page.clock.install();
  await page.evaluate(() => window.startModelCatalogAutoRefresh());
  await page.clock.fastForward(5100);
  await expect.poll(() => state.attempts).toBe(1);
  await expect(flag).toHaveCount(1);
  state.skipped = false;
  state.fallback = null;
  await page.clock.fastForward(3600000);
  await expect(flag).toHaveCount(0);
  assert.equal(state.attempts, 2);
});

test('Asta schedule polling keeps an enable failure until the action succeeds', async (t) => {
  const { page, state } = await mount(t, 760, '#card', 'enable failed');
  const button = page.locator('.asta-card-action');
  await expect(page.locator('.asta-card-title')).toContainText('test');
  const original = await button.boundingBox();
  await button.click();
  await page.locator('.app-toast button').click();
  const flag = page.locator('.asta-card .ui-error-indicator');
  await expect(flag).toBeVisible();
  assert.deepEqual(await button.boundingBox(), original);
  await expect.poll(() => state.polls).toBeGreaterThanOrEqual(2);
  await page.clock.fastForward(15500);
  await expect.poll(() => state.polls).toBeGreaterThanOrEqual(3);
  await expect(flag).toBeVisible();
  assert.equal(state.attempts, 1);
  state.error = '';
  await flag.click();
  await page.locator('.ui-error-detail button').click();
  await expect(button).toBeDisabled();
  await expect(flag).toHaveCount(0);
  assert.equal(state.attempts, 2);
  assert.equal(state.enabled, true);
});
