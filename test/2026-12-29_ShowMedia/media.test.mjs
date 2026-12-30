import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import { build } from 'vite';
import vue from '@vitejs/plugin-vue';
import { checkMediaControls, checkTouchMedia } from '../2026-12-31_MediaControls/desktop.mjs';

test('show_media in MarkdownRenderer', async (t) => {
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
        name: 'app',
        formats: ['iife']
      }
    }
  });
  const output = [bundle].flat().flatMap((b) => b.output);
  const browser = await chromium.launch();
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 390, height: 760 } });
  const errors = [];
  const generate = (args) =>
    execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', ...args, 'pipe:1']);
  const wav = generate(['anullsrc=r=8000:cl=mono', '-t', '6', '-f', 'wav']);
  const film = generate(['color=c=blue:s=160x100:r=8', '-t', '3', '-c:v', 'libvpx', '-f', 'webm']);
  const setup = async (page) => {
    page.on('pageerror', (e) => errors.push(e.message));
    await page.route('**/*', (route) => {
      const url = route.request().url();
      if (url === 'https://fixture.test/')
        return route.fulfill({
          contentType: 'text/html',
          body: '<div class="messages-area"><div class="text-content" id="fixture"></div></div>'
        });
      if (url.endsWith('.wav') || url.endsWith('.webm')) {
        const [body, contentType] = url.endsWith('.wav')
          ? [wav, 'audio/wav']
          : [film, 'video/webm'];
        // A streamed HTTP 200 without range support gives Chromium a zero-length seekable range.
        const range = /^bytes=(\d+)-(\d*)$/.exec(route.request().headers().range ?? '');
        if (!range) return route.fulfill({ contentType, body });
        const start = Number(range[1]);
        const end = Math.min(body.length - 1, range[2] ? Number(range[2]) : body.length - 1);
        if (start > end)
          return route.fulfill({
            status: 416,
            headers: { 'Content-Range': `bytes */${body.length}` }
          });
        return route.fulfill({
          status: 206,
          headers: {
            'Accept-Ranges': 'bytes',
            'Content-Range': `bytes ${start}-${end}/${body.length}`
          },
          contentType,
          body: body.subarray(start, end + 1)
        });
      }
      return route.fulfill({
        contentType: 'image/svg+xml',
        body: '<svg xmlns="http://www.w3.org/2000/svg" width="240" height="180"><rect width="100" height="80"/></svg>'
      });
    });
    await page.goto('https://fixture.test/');
    for (const asset of output.filter((x) => x.fileName.endsWith('.css')))
      await page.addStyleTag({ content: asset.source });
    await page.addScriptTag({ content: output.find((x) => x.type === 'chunk').code });
    return (text) => page.evaluate((v) => window.fixture.update(v), text);
  };
  const update = await setup(page);
  const group =
    '<show_media>' +
    [1, 2, 3, 4].map((n) => `<image src="https://fixture.test/${n}.png" alt="${n}" />`).join('\n') +
    '</show_media>';
  await t.test('unclosed groups, code examples and mixed groups cannot load children', async () => {
    await update(group.slice(0, -5));
    assert.equal(await page.locator('img').count(), 0);
    await update('`' + group + '`\n\n```html\n' + group + '\n```');
    assert.equal(await page.locator('.show-media').count(), 0);
    await update('<show_media><image src="x.gif"/><audio src="a.wav"/></show_media>');
    assert.equal(await page.locator('.show-media .error').count(), 1);
    assert.equal(await page.locator('img,audio').count(), 0);
  });
  await t.test('gallery, zoom, next, page setting and stream stability', async () => {
    await update(group);
    assert.equal(await page.locator('.photo').count(), 4);
    await page.waitForFunction(() => document.querySelector('.rail').scrollWidth > 400);
    await page.evaluate(() => {
      window.rail = document.querySelector('.rail');
      window.rail.scrollLeft = 130;
    });
    await update(group + '\n\nmore <show_ui js="off">test</show_ui>');
    assert.equal(
      await page.evaluate(
        () => window.rail === document.querySelector('.rail') && window.rail.scrollLeft === 130
      ),
      true
    );
    await page.locator('.photo').nth(2).click();
    const preview = page.locator('.image-lightbox__img');
    assert.match(await preview.getAttribute('src'), /3.png/);
    await page.keyboard.press('ArrowRight');
    assert.match(await preview.getAttribute('src'), /4.png/);
    await preview.dblclick();
    assert.match(await preview.getAttribute('style'), /scale\(2\)/);
    await page.keyboard.press('Escape');
    await page.evaluate(() => window.fixture.setMediaLayout('pages'));
    assert.equal(await page.locator('.pages').count(), 1);
    await update('<show_media src="a.gif"/>');
    assert.equal(await page.locator('.pages').count(), 0);
    assert.equal(await page.locator('.photo').count(), 1);
  });
  await t.test('chat isolation, escaped data and worktree origin', async () => {
    assert.deepEqual(
      await page.evaluate(() => {
        const { mediaUrl, parseMedia } = window.fixture;
        return [
          mediaUrl('private.png', true),
          mediaUrl('javascript:foo', false),
          new URL(mediaUrl('a.png', false, '@worktree/abc'), location.href).searchParams.get(
            'path'
          ),
          parseMedia('<show_media src="a.mp4" title="a &amp; b"/>')[0].name
        ];
      }),
      ['', '', '@worktree/abc/a.png', 'a & b']
    );
  });
  await t.test('audio cover, progress and exclusive playback with video', async () => {
    const content =
      '<show_media><audio src="https://fixture.test/a.wav"/><audio src="https://fixture.test/b.wav" poster="https://fixture.test/p.png"/></show_media>\n\n<show_media src="https://fixture.test/x.webm"/>';
    await update(content);
    assert.equal(await page.locator('.covered').count(), 1);
    await page.waitForFunction(
      () => [...document.querySelectorAll('audio,video')].every((el) => el.readyState >= 1),
      null,
      { timeout: 5000 }
    );
    assert.equal(await page.locator('.bars').count(), 0);
    await page.locator('.audio .controls button').first().click();
    await page.waitForFunction(() => document.querySelector('audio').currentTime > 0);
    await page.waitForFunction(() => document.querySelectorAll('.bars i').length === 80, null, {
      timeout: 4000
    });
    await update(content + '\n\ntail');
    assert.equal(
      await page
        .locator('audio')
        .first()
        .evaluate((el) => el.paused),
      false
    );
    await page.locator('.film video').click();
    await page.waitForFunction(() => document.querySelector('video').currentTime > 0);
    assert.equal(
      await page
        .locator('audio')
        .first()
        .evaluate((el) => el.paused),
      true
    );
    await page.locator('.film .volume-trigger').click();
    await page.locator('.volume input').evaluate((el) => {
      el.value = '0.25';
      el.dispatchEvent(new Event('input'));
    });
    assert.equal(await page.locator('video').evaluate((el) => el.volume), 0.25);
    await update('done');
  });
  await checkMediaControls(t, page, update, group);
  await t.test('touch Web keeps controls outside the picture without hover', async () => {
    const touch = await browser.newPage({ viewport: { width: 320, height: 720 }, hasTouch: true });
    await checkTouchMedia(touch, await setup(touch));
  });
  assert.deepEqual(errors, []);
});
