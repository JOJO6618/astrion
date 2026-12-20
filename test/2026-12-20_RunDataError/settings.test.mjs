import assert from 'node:assert/strict';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';
import vue from '@vitejs/plugin-vue';
import { chromium } from '@playwright/test';

// Compile the real tab, indicator and popover. Isolate unrelated settings and all network I/O.
async function bundle() {
  const fixtures = new Map([
    ['fixture-entry', `
      import { createApp } from 'vue';
      import GeneralTab from '@/components/settings/tabs/GeneralTab.vue';
      import { t } from '@/locales';
      const app = createApp(GeneralTab);
      app.provide('personalizationContext', { form: {}, subAgentModels: { value: [] }, wsDescKey: key => key });
      app.config.globalProperties.$t = t;
      app.mount('#app');`],
    ['@/locales', `import settings from '@/locales/zh-CN/settings.ts';
      export const t = key => key.split('.').reduce((obj, k) => obj?.[k], { settings }) || key;`],
    ['@/stores/ui', `window.notices = [];
      export const useUiStore = () => ({ toastQueue: [], pushToast: e => window.notices.push(e),
        dismissToast() {}, updateToast() {} });`],
    ['@/stores/commandBlocking', 'export const useCommandBlockingStore = () => ({ loaded: true });'],
    ['@/utils/desktopPlatform', 'export const isDesktopShell = () => true, desktopPlatform = () => "windows";'],
    ['empty', 'export default { render() { return null; } };']
  ]);
  const result = await build({
    configFile: false, logLevel: 'error',
    plugins: [{
      name: 'settings-fixtures', enforce: 'pre',
      resolveId(id) {
        if (fixtures.has(id)) return `\0${id}`;
        if (/(UiModelSelect|UiSelect|UiSwitch|UiIcon|HostPasswordSettings|CrossPetSettings)\.vue$/.test(id)) return '\0empty';
        if (id.startsWith('@/')) return this.resolve(fileURLToPath(new URL(`../../static/src/${id.slice(2)}`, import.meta.url)));
      },
      load(id) { if (id.startsWith('\0')) return fixtures.get(id.slice(1)); }
    }, vue()],
    build: { write: false, rollupOptions: { input: 'fixture-entry', output: { format: 'iife' } } }
  });
  return result.output.find(item => item.type === 'chunk').code;
}

test('old failures are silent and can be cleared explicitly, live failures still notify', async t => {
  const code = await bundle();
  const browser = await chromium.launch({ channel: process.env.TEST_BROWSER_CHANNEL });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 1000, height: 1200 } });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on('pageerror', err => errors.push(err.message));
  page.on('console', msg => {
    if (msg.type() === 'error' && !msg.text().startsWith('Failed to load resource')) errors.push(msg.text());
  });
  let record = { last_error: "EPERM: operation not permitted, mkdir 'E:\\'", last_error_id: 'old' };
  const requests = [];
  await page.route('**/*', async route => {
    const req = route.request();
    const path = new URL(req.url()).pathname;
    if (path === '/settings') return route.fulfill({ contentType: 'text/html', body: '<div id="app"></div>' });
    if (path === '/api/desktop/rundata/info') return route.fulfill({ json: { success: true, active_path: 'original', ...record } });
    if (path === '/api/desktop/rundata/dismiss-error') {
      requests.push(req.postDataJSON());
      if (requests.length === 1) return route.fulfill({ status: 500, json: { success: false } });
      if (requests.length === 2) {
        record = { last_error: 'verification_failed', last_error_id: 'new' };
        return route.fulfill({ json: { success: true, dismissed: false } });
      }
      record = {};
      return route.fulfill({ json: { success: true, dismissed: true } });
    }
    if (path === '/api/project/pick-folder') return route.fulfill({ status: 500, json: { error: 'live failure' } });
    return route.abort();
  });
  const field = page.getByLabel('数据目录路径');
  const marker = page.locator('.ui-error-indicator');
  const clear = page.getByRole('button', { name: '清除此记录' });
  async function open() {
    await page.goto('http://fixture.test/settings');
    await page.addScriptTag({ content: code });
    assert.deepEqual(errors, []);
    await field.waitFor();
    await page.waitForFunction(() => document.querySelector('input[aria-label="数据目录路径"]')?.value === 'original');
    assert.deepEqual(await page.evaluate(() => window.notices), []);
  }
  await open();
  await field.fill('unsaved');
  await marker.click();
  await page.getByText('上次数据迁移失败', { exact: false }).waitFor();
  await page.getByText(/EPERM/).waitFor();
  await page.keyboard.press('Escape');
  await clear.waitFor({ state: 'hidden' });
  assert.equal(requests.length, 0);
  await marker.press('Enter');
  await clear.click();
  await page.getByText(/未能清除/).waitFor();
  await clear.click();
  await page.getByText(/复制后的校验未通过/).waitFor();
  await clear.click();
  await marker.waitFor({ state: 'detached' });
  assert.equal(await field.inputValue(), 'unsaved');
  assert.deepEqual(requests, ['old', 'old', 'new'].map(error_id => ({ error_id })));
  await open();
  assert.equal(await marker.count(), 0);
  await page.getByLabel('在文件管理器中选择').click();
  await page.waitForFunction(() => window.notices.some(n => n.message.includes('live failure')));
  assert.deepEqual(errors, []);
});
