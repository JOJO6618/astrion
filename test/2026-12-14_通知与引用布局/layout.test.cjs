// node --test test/2026-12-14_通知与引用布局/layout.test.cjs
const { test, before, after } = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { resolve } = require('node:path');
const { chromium } = require('@playwright/test');
const { parse, compileScript } = require('@vue/compiler-sfc');
const ts = require('typescript');
const sass = require('sass');

const src = (path) => resolve(__dirname, '../../static/src', path);
let browser;
before(async () => { browser = await chromium.launch(); });
after(async () => { await browser?.close(); });

// 挂载真实模板和样式。只替换工作区、翻译、外部交互等与尺寸无关的依赖。
async function fixture(t) {
  const page = await browser.newPage({ viewport: { width: 900, height: 720 } });
  t.after(() => page.close());
  page.setDefaultTimeout(3500);
  await page.setContent('<base href="http://fixture.invalid/"><div id="app"></div><span id="anchor">引用</span>');
  await page.addScriptTag({ path: require.resolve('vue/dist/vue.global.prod.js') });
  await page.evaluate(() => {
    const noop = () => {};
    window.deps = {
      t: key => key, displayFilePath: path => path, iconSrcStyle: noop,
      fileRequestUrl: (endpoint, path) => `${endpoint}?${new URLSearchParams({ path })}`,
      useUiStore: () => ({}), useQuickDockStore: noop, storeToRefs: () => ({ toastQueue: Vue.ref([]) }),
      upgradeCitationFavicons: noop, keepCitationPopover: noop, leaveCitationPopover: noop
    };
    window.load = name => name === 'vue' ? Vue : name.endsWith('CloseButton.vue') ? window.CloseButton : deps;
  });
  return page;
}

async function component(page, name, filename) {
  const { descriptor } = parse(readFileSync(src(`components/${filename}`), 'utf8'), { filename });
  const script = compileScript(descriptor, { id: name, inlineTemplate: true });
  const js = ts.transpile(script.content, { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS });
  await page.addScriptTag({ content: `window.${name} = {}; (function(require, exports){${js}\n})(window.load, window.${name});` });
  for (const style of descriptor.styles) await page.addStyleTag({ content: style.content });
}

test('长请求 ID 和连续路径在窄屏与桌面通知内换行，关闭按钮留在框内', async t => {
  const page = await fixture(t);
  await component(page, 'CloseButton', 'common/CloseButton.vue');
  await component(page, 'ToastStack', 'shell/ToastStack.vue');
  await page.addStyleTag({ content: sass.compile(src('styles/components/panels/_resource-panel.scss')).css });
  await page.evaluate(() => {
    deps.storeToRefs = () => ({ toastQueue: Vue.ref([{
      id: 1, type: 'error', title: 'ID_' + 'ab34'.repeat(26), message: '/tmp/' + 'x'.repeat(150) + '.json'
    }]) });
    const app = Vue.createApp(ToastStack.default);
    app.config.globalProperties.$t = deps.t;
    app.mount('#app');
  });
  for (const width of [900, 320]) {
    await page.setViewportSize({ width, height: 720 });
    const size = await page.locator('.app-toast').evaluate(el => ({
      width: el.clientWidth, content: el.scrollWidth,
      closeInside: el.querySelector('button').getBoundingClientRect().right <= el.getBoundingClientRect().right,
      wrapped: [...el.querySelector('.app-toast-body').children].every(node => node.offsetHeight > 30)
    }));
    assert.equal(size.content, size.width);
    assert.ok(size.closeInside && size.wrapped);
    t.diagnostic(JSON.stringify(size));
  }
});

async function card(t, files, reducedMotion = 'no-preference') {
  const page = await fixture(t);
  await page.emulateMedia({ reducedMotion });
  await component(page, 'CitationCard', 'chat/CitationCard.vue');
  const pending = new Map();
  // 主动控制响应顺序，确保测量时下一张图仍未返回。
  await page.route('**/api/file/content?*', async route => {
    const path = new URL(route.request().url()).searchParams.get('path');
    if (path !== files[0]) await new Promise(resolve => pending.set(path, resolve));
    if (path === 'bad.png') return route.abort();
    const height = path === 'wide.png' ? 140 : 400;
    await route.fulfill({ contentType: 'image/svg+xml', body: `<svg xmlns="http://www.w3.org/2000/svg" width="600" height="${height}"/>` });
  });
  await page.evaluate(names => {
    document.querySelector('#anchor').style.cssText = 'position:fixed;bottom:30px';
    const annotations = names.map(name => ({ id: name, type: 'file_citation', file_path: name, file_name: name }));
    Vue.createApp(CitationCard.default, { card: { anchor: document.querySelector('#anchor'), annotations } }).mount('#app');
  }, files);
  await page.locator('.cp-image').evaluate(img => img.decode());
  const panel = page.locator('.citation-popover');
  const measure = () => panel.evaluate(el => [el.offsetHeight, el.offsetTop]);
  const settled = () => page.waitForFunction(() => {
    const el = document.querySelector('.citation-popover');
    return !el.style.height && !el.classList.contains('is-resizing') && el.querySelector('.cp-image').complete;
  });
  const step = async (path, direction = 1) => {
    const request = page.waitForRequest(req => req.url().endsWith(`path=${path}`));
    await panel.locator('.cp-pager-btn').nth(direction).click();
    await request;
    await page.waitForFunction(() => !document.querySelector('.is-paging-out'));
    assert.ok(pending.has(path));
  };
  return { page, measure, settled, step, release: name => pending.get(name)() };
}

for (const motion of ['no-preference', 'reduce']) {
  test(`等高图片等待和加载后均保持高度与位置 (${motion})`, async t => {
    const c = await card(t, ['first.png', 'second.png'], motion);
    const before = await c.measure();
    await c.step('second.png');
    const waiting = await c.measure();
    c.release('second.png');
    await c.settled();
    const after = await c.measure();
    t.diagnostic(JSON.stringify({ before, waiting, after }));
    assert.deepEqual(waiting, before);
    assert.deepEqual(after, before);
  });
}

test('连续切图时旧请求先返回不解除新页高度，宽图加载后按实际比例缩小', async t => {
  const c = await card(t, ['first.png', 'slow.png', 'wide.png']);
  const before = await c.measure();
  await c.step('slow.png');
  await c.step('wide.png');
  c.release('slow.png');
  await c.page.waitForTimeout(220); // 覆盖一次 120ms 高度动画
  assert.deepEqual(await c.measure(), before);
  c.release('wide.png');
  await c.settled();
  const after = await c.measure();
  assert.ok(after[0] < before[0]);
  assert.equal(after[0] + after[1], before[0] + before[1]);
  assert.equal(await c.page.locator('.cp-image').evaluate(img => img.naturalHeight), 140);
  t.diagnostic(JSON.stringify({ before, after }));
});

test('损坏图片释放高度和滚动锁，仍可向后翻页', async t => {
  const c = await card(t, ['first.png', 'bad.png', 'last.png']);
  const before = await c.measure();
  await c.step('bad.png');
  c.release('bad.png');
  await c.settled();
  assert.ok((await c.measure())[0] < before[0]);
  await c.step('last.png');
  c.release('last.png');
  await c.settled();
  assert.deepEqual(await c.measure(), before);
});
