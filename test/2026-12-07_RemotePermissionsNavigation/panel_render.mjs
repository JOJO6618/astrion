import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { createServer } from 'vite';
import { chromium } from '@playwright/test';
const server = await createServer({ base: '/', server: { host: '127.0.0.1', port: 5173, strictPort: false } });
await server.listen();
const base = server.resolvedUrls.local[0];
const browser = await chromium.launch({ headless: true });
try {
  const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
  const patches = [];
  const binding = { id: 'binding', device: '目标电脑', workspace: '项目工作区', environment: { execution_mode: 'sandbox', network_access: 'restricted' }, policy: { allow_direct: true } };
  await page.route('**/api/remote/workspaces/**/environment*', async route => {
    if (route.request().method() === 'PATCH') {
      patches.push(route.request().postDataJSON());
      binding.environment = patches.at(-1).environment;
    }
    await route.fulfill({ json: { binding } });
  });
  await page.goto(base + 'test/2026-12-07_RemotePermissionsNavigation/sandbox-panel.html');
  const options = page.locator('.permission-switcher__remote .permission-switcher__item');
  await options.first().waitFor();
  assert.equal(await options.count(), 4);
  const properties = locator => locator.evaluate(el => {
    const s = getComputedStyle(el); return { display: s.display, direction: s.flexDirection, border: s.borderWidth, radius: s.borderRadius, color: s.color, font: s.fontFamily, padding: s.padding };
  });
  assert.deepEqual(await properties(options.first()), await properties(page.locator('#local-reference')));
  assert.equal(await options.first().locator('.permission-switcher__item-desc').count(), 1);
  assert.equal(await options.first().locator('.permission-switcher__item-check').count(), 1);
  const menu = await page.locator('.permission-switcher__menu').boundingBox();
  assert.ok(menu.x >= 0 && menu.x + menu.width <= 390);
  await page.screenshot({ path: fileURLToPath(new URL('sandbox-light.png', import.meta.url)) });
  await page.evaluate(() => document.documentElement.dataset.theme = 'dark');
  await page.screenshot({ path: fileURLToPath(new URL('sandbox-dark.png', import.meta.url)) });
  // Drive the actual confirmation promise, checking that cancel never PATCHes.
  await options.nth(1).click();
  await page.waitForFunction(() => window.fixtureUi.confirmDialog?.visible);
  assert.equal(patches.length, 0);
  await page.evaluate(() => window.fixtureUi.resolveConfirm(false));
  await page.waitForFunction(() => !document.querySelectorAll('.permission-switcher__remote .permission-switcher__item')[1].disabled);
  assert.equal(patches.length, 0);
  await options.nth(1).click();
  await page.waitForFunction(() => window.fixtureUi.confirmDialog?.visible);
  await page.evaluate(() => window.fixtureUi.resolveConfirm(true));
  await page.waitForFunction(() => document.querySelectorAll('.permission-switcher__remote .permission-switcher__item')[1].getAttribute('aria-pressed') === 'true');
  assert.equal(patches.length, 1);
  assert.equal(patches[0].environment.execution_mode, 'direct');
  assert.equal(await options.nth(2).isDisabled(), true);
  assert.equal(await options.nth(3).isDisabled(), true);
  console.log(JSON.stringify({ passed: true, cases: ['actual Vue Remote component', 'shared local menu styles', 'descriptions and selected checks', 'mobile bounds', 'light and dark render', 'direct confirmation cancel and accept', 'direct disables network options'] }));
} finally { await browser.close(); await server.close(); }
