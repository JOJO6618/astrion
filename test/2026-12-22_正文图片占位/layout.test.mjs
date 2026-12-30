import { test } from 'node:test';
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import { build } from 'vite';
import vue from '@vitejs/plugin-vue';

const near = (a, b) => assert.ok(Math.abs(a - b) <= 1, `${a} vs ${b}`);
const svg = (width, height) => ({
  contentType: 'image/svg+xml',
  body: `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}"/>`
});

test('inline images in a real virtualized ChatArea', async (t) => {
  const bundle = await build({
    configFile: false,
    logLevel: 'error',
    plugins: [vue()],
    define: { 'process.env.NODE_ENV': JSON.stringify('production') },
    resolve: { alias: { '@': resolve('static/src') } },
    build: {
      write: false,
      minify: false,
      lib: {
        entry: fileURLToPath(new URL('./fixture.js', import.meta.url)),
        name: 'imageFixture',
        formats: ['iife']
      }
    }
  });
  const output = [bundle].flat().flatMap((b) => b.output);
  const browser = await chromium.launch();
  t.after(() => browser.close());
  const page = await browser.newPage();
  const errors = [];
  const requests = new Map();
  page.on('pageerror', (e) => errors.push(e.stack));
  await page.route('**/*', (route) => {
    const url = new URL(route.request().url());
    if (url.pathname === '/')
      return route.fulfill({
        contentType: 'text/html',
        body: '<!doctype html><div id="app" class="chat-container"></div>'
      });
    if (url.pathname.endsWith('.svg')) requests.set(url.pathname, route);
    else return route.abort();
  });
  async function mount(mode = 'long', identity = '', width = 700) {
    requests.clear();
    await page.goto('https://fixture.test/');
    for (const item of output.filter((i) => i.fileName.endsWith('.css'))) {
      await page.addStyleTag({ content: item.source });
    }
    await page.addStyleTag({
      content: `* { box-sizing:border-box; margin:0; padding:0; }
      #app {height:400px; width:${width}px; --conversation-font-scale:1; --border-default:#aaa}
      .text-content p {line-height:24px; margin:0}`
    });
    await page.addScriptTag({ content: output.find((i) => i.type === 'chunk').code });
    assert.deepEqual(errors, []);
    const data = await page.evaluate((args) => window.fixture.mount(args), [mode, identity]);
    assert.deepEqual(errors, []);
    return data;
  }
  async function finish(name, response) {
    assert.ok(requests.has(name), `no request for ${name}`);
    await requests.get(name).fulfill(response);
    await page.waitForFunction(
      (path) =>
        [...document.querySelectorAll('img[src]')].some(
          (img) => img.src.endsWith(path) && !img.hasAttribute('data-chat-image-src')
        ),
      name,
      { timeout: 2500 }
    );
    return page.evaluate(async () => {
      await window.fixture.frames();
      return window.fixture.read();
    });
  }
  await t.test('upper image grows upwards, lower Markdown image grows downwards', async () => {
    const initial = await mount();
    const upper = await finish('/card.svg', svg(1200, 800));
    assert.ok(upper.top - initial.top > 200);
    near(upper.y, initial.y);
    const lower = await finish('/ordinary.svg', svg(310, 210));
    near(lower.top, upper.top);
    near(lower.y, initial.y);
    assert.equal(lower.images[1].height, 210);
  });
  await t.test(
    'reload restores both dimensions before response at different rail widths',
    async () => {
      for (const width of [700, 510]) {
        const before = await mount('long', '', width);
        assert.ok(before.images[0].height > 120);
        assert.equal(before.images[1].height, 210);
        const after = await finish('/card.svg', svg(1200, 800));
        near(after.images[0].height, before.images[0].height);
        near(after.images[0].width, before.images[0].width);
        near(after.top, before.top);
      }
    }
  );
  await t.test('other conversations start cold and errors preserve reading position', async () => {
    const initial = await mount('long', 'other');
    assert.ok(initial.images[0].height < 10);
    const failed = await finish('/card.svg', { status: 404, body: '' });
    near(failed.y, initial.y);
    assert.equal(await page.locator('.chat-inline-image__error').count(), 1);
  });
  await t.test('changed file sizes refresh the next layout, including tall images', async () => {
    for (const [w, h] of [
      [300, 4500],
      [42, 32],
      [500, 500]
    ]) {
      const initial = await mount();
      const result = await finish('/card.svg', svg(w, h));
      const next = await mount();
      near(initial.y, result.y);
      near(next.images[0].height, result.images[0].height);
      near(next.images[0].width, result.images[0].width);
    }
  });
  await t.test('a fully preceding row receives no duplicate virtua adjustment', async () => {
    const initial = await mount('rows', 'rows');
    const result = await finish('/card.svg', svg(600, 400));
    near(result.y, initial.y);
  });
  await t.test(
    'preload above the viewport, release far away and restore before the next response',
    async () => {
      const far = await mount('far', 'preload');
      assert.equal(requests.size, 0);
      const move = (px) => page.evaluate((delta) => window.fixture.move(delta), px);
      const nearTop = await move(far.y + 300);
      assert.ok(nearTop.y < 0);
      const shown = await finish('/card.svg', svg(1200, 800));
      near(nearTop.y, shown.y);
      const away = await move(1200);
      assert.equal(away.images[0].src, null);
      near(away.images[0].height, shown.images[0].height);
      near(away.y, shown.y - 1200);
      const back = await move(-1200);
      near(back.images[0].height, shown.images[0].height);
      near(back.y, shown.y);
      assert.ok(back.images[0].src);
    }
  );
  await t.test(
    'slow images that settle after scrolling away preserve the new position',
    async () => {
      await mount('long', 'slow');
      const away = await page.evaluate(() => window.fixture.move(1100));
      await requests.get('/card.svg').fulfill(svg(800, 400));
      await page.waitForFunction(
        () => {
          const [img] = window.fixture.read().images;
          return img.src === null && img.height > 100;
        },
        null,
        { timeout: 2500 }
      );
      const after = await page.evaluate(() => window.fixture.read());
      near(after.y, away.y);
    }
  );
  await t.test('simultaneous loads keep every sampled frame anchored', async () => {
    const before = await mount('long', 'batch');
    await page.evaluate(() => window.fixture.trace());
    await Promise.all([finish('/card.svg', svg(820, 650)), finish('/ordinary.svg', svg(240, 330))]);
    const samples = await page.evaluate(() => window.fixture.stopTrace());
    assert.ok(samples.length >= 5);
    for (const sample of samples) near(sample, before.y);
  });
  await t.test(
    'virtua removes the entire message and remounts it with its correct size',
    async () => {
      await mount('virtual', 'remount');
      const shown = await finish('/card.svg', svg(600, 360));
      const away = await page.evaluate(() => window.fixture.move(2100));
      assert.equal(away.images.length, 0);
      const back = await page.evaluate((delta) => window.fixture.move(delta), shown.top - away.top);
      near(back.images[0].height, shown.images[0].height);
      near(back.y, shown.y);
    }
  );
  await t.test('locked bottom stays locked', async () => {
    await mount('bottom', 'bottom');
    const result = await finish('/card.svg', svg(360, 700));
    near(result.remain, 0);
    assert.equal(result.state.escapedFromLock, false);
  });
  assert.deepEqual(errors, []);
});
