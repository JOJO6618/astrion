import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';
import vue from '@vitejs/plugin-vue';
import { chromium, expect } from 'playwright/test';

let browser, js, css;
before(async () => {
  const bundle = await build({
    configFile: false,
    publicDir: false,
    logLevel: 'error',
    plugins: [vue()],
    resolve: { alias: { '@': resolve('static/src') } },
    define: { 'process.env.NODE_ENV': '"production"' },
    build: {
      write: false,
      minify: false,
      lib: {
        entry: fileURLToPath(new URL('fixture.ts', import.meta.url)),
        formats: ['iife'],
        name: 'ComputerFeedback'
      }
    }
  });
  const { output } = Array.isArray(bundle) ? bundle[0] : bundle;
  js = output.find((file) => file.type === 'chunk').code;
  css = output.find((file) => file.fileName.endsWith('.css')).source;
  browser = await chromium.launch();
});
after(() => browser?.close());

async function mount(t, hash = '') {
  const page = await browser.newPage({ reducedMotion: 'reduce' });
  const errors = [];
  page.setDefaultTimeout(3500);
  page.on('pageerror', (error) => errors.push(error.message));
  t.after(async () => {
    await page.close();
    assert.deepEqual(errors, []);
  });
  await page.route('**/*', (route) =>
    route.request().isNavigationRequest()
      ? route.fulfill({ contentType: 'text/html', body: '<!doctype html><div id="app"></div>' })
      : route.abort()
  );
  await page.goto('https://fixture.invalid/' + hash);
  await page.addStyleTag({ content: css });
  await page.addScriptTag({ content: js });
  assert.deepEqual(errors, []);
  return page;
}

test('preview actions keep their nodes and stop messages belong to one source', async (t) => {
  const page = await mount(t);
  const action = page.locator('.cu-take');
  await page.evaluate(() => {
    // A synthetic pixel exercises the image decoder without accessing any screen.
    const pixel = document.createElement('canvas');
    pixel.width = pixel.height = 1;
    window.fixture.frame({ frame: pixel.toDataURL().split(',')[1] });
  });
  await page.locator('.cu-picture img').waitFor();
  const button = await action.elementHandle();
  const image = await page.locator('.cu-picture img').elementHandle();
  await action.dispatchEvent('click');
  await expect(action).toHaveText('交还给智能体');
  assert(await button.evaluate((el) => el === document.querySelector('.cu-controls .cu-take')));
  await page.evaluate(() => {
    window.fixture.frame({ retrying: true, error: 'retry' });
    window.fixture.setLocale('en-US');
  });
  assert(await image.evaluate((el) => el === document.querySelector('.cu-picture img')));
  await expect(action).toHaveText('Return to agent');
  await action.dispatchEvent('click');
  await expect(action).toHaveText('Take over');
  await page.evaluate(() => window.fixture.frame({ error: 'stopped' }));
  await expect(page.locator('.cu-picture > .cu-stopped')).toHaveCount(1);
  await expect(page.locator('.cu-pip > [role=status], .cu-pip footer')).toHaveCount(0);
  await page.evaluate(async () => {
    const f = window.fixture;
    f.target.window_ref = f.state.current = 'next';
    await f.refresh();
  });
  await expect(page.locator('.cu-stopped')).toHaveCount(0);
});

test('hand-back menu stays on the existing computer row and the switch is independent', async (t) => {
  const page = await mount(t);
  await page.evaluate(async () => {
    window.fixture.state.current = '';
    await window.fixture.refresh();
  });
  const row = page.locator('.quick-menu__computer');
  const toggle = row.locator('button[aria-pressed]');
  const button = await toggle.elementHandle();
  const count = await page.locator('.quick-menu__view > *').count();
  await page.evaluate(async () => {
    window.fixture.target.taken = true;
    await window.fixture.refresh();
  });
  await expect(row.locator('.quick-menu__held button')).toHaveCount(1);
  assert.equal(await page.locator('.quick-menu__view > *').count(), count);
  assert(await button.evaluate((el) => el.isConnected));
  await row.locator('.quick-menu__held button').click();
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('Escape');
  await row.locator('label').click();
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
  await expect(row.locator('.quick-menu__held')).toHaveCount(1);
});

test('failed polling keeps the target and shows one recoverable error without creating a row', async (t) => {
  const page = await mount(t);
  await page.locator('.cu-panel').waitFor();
  await page.evaluate(async () => {
    const f = window.fixture;
    f.state.summaryFailure = true;
    await f.refresh();
    await f.refresh();
  });
  await expect(page.locator('.app-toast-message')).toHaveText('summary failed');
  await expect(page.locator('.cu-controls strong')).toHaveText('Test window');
  await page.evaluate(async () => {
    window.fixture.dismiss();
    await window.fixture.refresh();
  });
  const flag = page.locator('.cu-panel .qd-window__header .ui-error-indicator');
  await expect(flag).toHaveCount(1);
  assert.equal(await page.evaluate(() => window.fixture.ui.toastQueue.length), 0);
  await flag.click();
  await page.evaluate(() => {
    window.fixture.state.summaryFailure = false;
  });
  await page.locator('.ui-error-detail button').click();
  await expect(flag).toHaveCount(0);
  await expect(page.locator('.cu-controls strong')).toHaveText('Test window');
});

test('permission refresh keeps prior results and separates a failed panel action from preflight', async (t) => {
  const page = await mount(t, '#settings');
  const row = page.locator('[data-cu-permission=ax]');
  const button = await row.locator('button').elementHandle();
  const rows = await page.locator('.cu-settings .stg-card > *').count();
  await page.evaluate(async () => {
    const f = window.fixture;
    f.state.permissionFailure = true;
    f.state.privacyFailure = true;
    await f.focus();
    await f.focus();
  });
  await expect(page.locator('.app-toast-message')).toHaveText('preflight failed');
  await expect(row.locator('[role=status]')).toContainText('上次检查为未授权');
  await expect(page.locator('[data-cu-permission=screen] [role=status]')).toContainText(
    '上次检查为已授权'
  );
  await page.evaluate(() => window.fixture.dismiss());
  const flag = page.locator('.cu-settings .ui-error-indicator');
  await expect(flag).toHaveCount(1);
  await button.click();
  await expect(page.locator('.app-toast-message').filter({ hasText: 'panel failed' })).toHaveCount(
    1
  );
  await expect(flag).toHaveCount(1);
  assert.equal(await page.locator('.cu-settings .stg-card > *').count(), rows);
  await page.evaluate(async () => {
    const f = window.fixture;
    f.state.permissionFailure = false;
    f.state.granted = true;
    await f.focus();
  });
  await expect(flag).toHaveCount(0);
  await expect(row.locator('[role=status]')).toHaveText('已授权');
  assert(await button.evaluate((el) => el.isConnected && el.disabled));
});

test('sandbox failure, retry and restart notice all keep the existing description and switch', async (t) => {
  const page = await mount(t, '#settings');
  const row = page.locator('.stg-toggle-row').filter({ has: page.locator('.data-access-title') });
  const button = await row.locator('button[role=switch]').elementHandle();
  const desc = await row.locator('.stg-row-desc').textContent();
  await page.evaluate(() => {
    window.fixture.state.accessFailure = true;
  });
  await button.click();
  await expect(page.locator('.app-toast-message')).toHaveText('offline');
  await page.evaluate(() => window.fixture.dismiss());
  const flag = row.locator('.ui-error-indicator');
  await flag.click();
  await page.evaluate(() => {
    window.fixture.state.accessFailure = false;
  });
  await page.locator('.ui-error-detail button').click();
  await expect(row.locator('.data-access-title [role=status]')).toHaveText('重启程序后生效');
  await expect(flag).toHaveCount(0);
  assert(
    await button.evaluate((el) => el.isConnected && el.getAttribute('aria-checked') === 'true')
  );
  await button.click();
  await expect(row.locator('[role=status]')).toHaveCount(0);
  assert.equal(await row.locator('.stg-row-desc').textContent(), desc);
  await expect(row.locator('.stg-row-copy > *')).toHaveCount(2);
});
