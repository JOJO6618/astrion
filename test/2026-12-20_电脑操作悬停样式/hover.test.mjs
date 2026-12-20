import assert from 'node:assert/strict';
import { test } from 'node:test';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, expect } from 'playwright/test';
import { build } from 'vite';
import vue from '@vitejs/plugin-vue';

// Use the existing synthetic computer store. No shell, desktop capture, or remote network.
test('computer menu hover and floating controls', async (t) => {
  const entry = fileURLToPath(
    new URL('../2026-12-19_电脑操作反馈稳定性/fixture.ts', import.meta.url)
  );
  const bundle = await build({
    configFile: false,
    publicDir: false,
    logLevel: 'error',
    plugins: [vue()],
    resolve: { alias: { '@': resolve('static/src') } },
    define: { 'process.env.NODE_ENV': '"production"' },
    build: { write: false, lib: { entry, formats: ['iife'], name: 'ComputerFeedback' } }
  });
  const { output } = Array.isArray(bundle) ? bundle[0] : bundle;
  const browser = await chromium.launch({ channel: process.env.PLAYWRIGHT_CHANNEL });
  t.after(() => browser.close());
  const page = await browser.newPage({ reducedMotion: 'reduce' });
  page.setDefaultTimeout(4000);
  await page.route('**/*', (route) =>
    route.request().isNavigationRequest()
      ? route.fulfill({ contentType: 'text/html', body: '<!doctype html><div id="app"></div>' })
      : route.abort()
  );
  await page.goto('https://fixture.invalid/');
  await page.addStyleTag({ content: output.find((f) => f.fileName.endsWith('.css')).source });
  await page.addScriptTag({ content: output.find((f) => f.type === 'chunk').code });

  const action = page.locator('.cu-take');
  await expect(action).toHaveText('接管操作');
  const measure = () =>
    action.evaluate((button) => {
      const text = document.createRange();
      text.selectNodeContents(button);
      const box = button.getBoundingClientRect();
      return {
        width: box.width,
        height: box.height,
        right: box.right,
        text: text.getBoundingClientRect().width
      };
    });
  const take = await measure();
  await action.dispatchEvent('click');
  await expect(action).toHaveText('交还给智能体');
  const give = await measure();
  await page.evaluate(() => window.fixture.setLocale('en-US'));
  await expect(action).toHaveText('Return to agent');
  const english = await measure();
  for (const size of [take, give, english]) {
    assert.equal(size.height, 28);
    assert.ok(Math.abs(size.width - size.text - 16) < 1, JSON.stringify(size));
    assert.equal(size.right, take.right);
  }
  t.diagnostic(`Button widths: ${take.width}, ${give.width}, ${english.width}`);
  await page.evaluate(async () => {
    window.fixture.state.current = '';
    await window.fixture.refresh();
  });
  const row = page.locator('.quick-menu__computer');
  const toggle = row.locator('button[aria-pressed]');
  const label = row.locator('label');
  const transparent = 'rgba(0, 0, 0, 0)';
  let hover;
  for (const part of [toggle, label]) {
    await part.hover();
    const state = await row.evaluate((el) => ({
      row: getComputedStyle(el).backgroundColor,
      main: getComputedStyle(el.querySelector('button[aria-pressed]')).backgroundColor,
      icon: getComputedStyle(el.querySelector('.quick-menu__icon')).color
    }));
    assert.notEqual(state.row, transparent);
    assert.equal(state.main, transparent);
    if (hover) assert.deepEqual(state, hover);
    hover = state;
  }
  const ordinary = page.locator('.quick-menu__view > button.quick-menu__item:enabled').first();
  await ordinary.hover();
  await expect(ordinary).toHaveCSS('background-color', hover.row);
  await expect(row).toHaveCSS('background-color', transparent);
  await page.keyboard.press('Tab');
  await toggle.focus();
  await expect(row).toHaveCSS('background-color', hover.row);
  await expect(toggle).toHaveCSS('background-color', transparent);
  await label.click();
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
});
