import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import vue from '@vitejs/plugin-vue';
import { chromium } from 'playwright';
import { build } from 'vite';

const entry = fileURLToPath(new URL('fixture.js', import.meta.url));
const target = { current: 'w', windows: [{ window_ref: 'w', title: 'Test' }] };
const display = { displays: [{ display_ref: 'd', bounds: { width: 1280, height: 800 } }] };
const fixture = {
  name: 'isolated-dock',
  enforce: 'pre',
  resolveId(id) {
    if (
      /\/(file|subAgent|backgroundCommand|workflow|input|preview|conversation|ui|personalization|browserTools|locales|workspaceRequestScope|fileOrigin|downloadFile)$/.test(
        id
      ) ||
      /\/(GoalWindow|WorkflowWindow|RunnerWindow|RunnerDetailPanel|TodoWindow|FileWindow|PreviewWindow|UiMenu)\.vue$/.test(
        id
      )
    )
      return entry;
  }
};

test('computer card in the live quick dock', async (t) => {
  const bundle = await build({
    configFile: false,
    logLevel: 'error',
    plugins: [fixture, vue()],
    resolve: { alias: { '@': resolve('static/src') } },
    define: { 'process.env.NODE_ENV': JSON.stringify('production') },
    build: { write: false, minify: false, lib: { entry, name: 'dockFixture', formats: ['iife'] } }
  });
  const output = [bundle].flat().flatMap((b) => b.output);
  const browser = await chromium.launch();
  t.after(() => browser.close());
  async function setup(
    t,
    { width = 1100, reducedMotion = 'no-preference', initial = {}, platform = 'darwin' } = {}
  ) {
    const page = await browser.newPage({ viewport: { width, height: 900 }, reducedMotion });
    // Match preload-view.cjs before the production menu and dock modules load.
    await page.addInitScript((platform) => {
      window.__ASTRION_DESKTOP__ = true;
      window.__ASTRION_PLATFORM__ = platform;
    }, platform);
    const errors = [];
    page.on('pageerror', (err) => errors.push(err.message));
    t.after(async () => {
      await page.close();
      assert.deepEqual(errors, []);
    });
    page.setDefaultTimeout(3500);
    await page.route('**/*', (route) =>
      route.fulfill({
        contentType: 'text/html',
        body: '<div id="fixture" style="display:flex"></div>'
      })
    );
    await page.goto('https://fixture.test/new');
    for (const file of output.filter((out) => out.fileName.endsWith('.css')))
      await page.addStyleTag({ content: file.source });
    await page.addScriptTag({ content: output.find((file) => file.type === 'chunk').code });
    await page.evaluate(async (initial) => {
      window.dockFixture.mount();
      await window.fixture.bind('c1', initial);
    }, initial);
    const update = (data) => page.evaluate((patch) => window.fixture.update(patch), data);
    const frames = () =>
      page.evaluate(
        () =>
          new Promise((resolve) =>
            requestAnimationFrame(() => requestAnimationFrame(() => resolve()))
          )
      );
    await frames();
    const events = () => page.evaluate(() => window.fixture.events.slice());
    const waitEvent = (event) =>
      page.waitForFunction((key) => window.fixture.events.includes(key), event);
    const panel = page.locator('.quick-dock .cu-panel');
    const collapsed = () =>
      page.locator('.quick-dock').evaluate((dock) => dock.classList.contains('quick-dock--empty'));
    return { page, panel, update, events, waitEvent, frames, collapsed };
  }

  await t.test(
    'only enabling at conversation start leaves the dock empty, including stale or held windows',
    async (t) => {
      const f = await setup(t, { initial: { enabled: false } });
      await f.page
        .locator('.quick-menu__item[aria-pressed]')
        .filter({ hasText: 'computer.title' })
        .click();
      await f.page.locator('.quick-menu .cu-create').waitFor();
      assert(await f.collapsed());
      await f.update({ current: 'gone', windows: [{ window_ref: 'old', taken: true }] });
      assert.equal(await f.panel.count(), 0);
      assert.equal(await f.page.locator('.quick-menu__held').count(), 1);
      assert(await f.collapsed());
      assert.deepEqual(await f.events(), []);
    }
  );
  await t.test(
    'a new target during hydration plays both animations once and retains the PiP switch',
    async (t) => {
      const f = await setup(t);
      assert.equal(await f.page.locator('.quick-dock--no-anim').count(), 1);
      await f.update(target);
      await f.waitEvent('animationend:qd-window-in');
      await f.waitEvent('transitionend');
      assert(!(await f.collapsed()));
      await f.update({ ...target, pip: false });
      await f.update({ ...target, ...display });
      await f.frames();
      assert.equal(await f.panel.count(), 1);
      assert.equal((await f.events()).filter((e) => e === 'animationstart:qd-window-in').length, 1);
      assert.equal((await f.events()).filter((e) => e === 'transitionstart').length, 1);
      await f.update({ ...display, enabled: false });
      assert.equal(await f.panel.count(), 1);
      await f.page.evaluate(() => window.fixture.events.splice(0));
      await f.update({});
      await f.waitEvent('animationend:qd-window-out');
      await f.waitEvent('transitionend');
      await f.panel.waitFor({ state: 'detached' });
      assert(await f.collapsed());
    }
  );
  await t.test(
    'Windows shows computer controls without a Mac virtual display creator',
    async (t) => {
      const f = await setup(t, { platform: 'win32' });
      const toggle = f.page
        .locator('.quick-menu__item[aria-pressed]')
        .filter({ hasText: 'computer.title' });
      assert.equal(await toggle.getAttribute('aria-pressed'), 'true');
      assert.equal(await f.page.locator('.quick-menu .cu-create').count(), 0);
      await f.update(target);
      await f.panel.waitFor();
      assert.equal(await f.panel.locator('.cu-create').count(), 0);
    }
  );
  await t.test(
    'first virtual display can be created from the menu and does not seed the next conversation',
    async (t) => {
      const f = await setup(t);
      await f.page.locator('.quick-menu .cu-create .quick-menu__item').click();
      await f.page.locator('.quick-menu .cu-create .cu-primary').click();
      await f.waitEvent('animationend:qd-window-in');
      await f.waitEvent('transitionend');
      assert.equal(await f.panel.locator('.cu-entry').count(), 1);
      await f.page.evaluate(() => window.fixture.dock.settleInitialContent());
      assert.equal(
        await f.page.evaluate(
          () => JSON.parse(localStorage.getItem('agents_quick_dock_conv_content')).c1
        ),
        false
      );
      await f.page.evaluate(() => window.fixture.bind('c2'));
      assert(await f.collapsed());
      await f.page.evaluate(() => window.fixture.bind('other', {}, true));
      assert.equal(await f.panel.count(), 0);
    }
  );
  await t.test(
    'initial restoration stays static, another card keeps the column open',
    async (t) => {
      const f = await setup(t, { initial: display });
      assert.equal(await f.panel.count(), 1);
      assert.deepEqual(await f.events(), []);
      await f.page.evaluate(() => {
        window.fixture.dock.setEditedFiles([{ path: 'existing' }]);
        window.fixture.dock.settleInitialContent();
      });
      await f.update({});
      await f.panel.waitFor({ state: 'detached' });
      assert(!(await f.collapsed()));
      await f.update(target);
      await f.waitEvent('animationend:qd-window-in');
      assert(!(await f.events()).includes('transitionstart'));
    }
  );
  await t.test('manual mode and user collapse survive desktop refreshes', async (t) => {
    const f = await setup(t);
    await f.page.evaluate(() => {
      window.fixture.other.form.quick_dock_auto_expand = false;
    });
    await f.update(target);
    assert(await f.collapsed());
    assert.equal(await f.panel.count(), 0);
    await f.page.evaluate(() => window.fixture.dock.manualExpand());
    await f.waitEvent('animationend:qd-window-in');
    await f.page.evaluate(() => {
      window.fixture.dock.userCollapsed = true;
    });
    await f.update(display);
    await f.panel.waitFor({ state: 'detached' });
    assert(await f.collapsed());
  });
  await t.test('a narrow layout refuses automatic opening', async (t) => {
    const f = await setup(t, { width: 530 });
    await f.update(display);
    assert(await f.collapsed());
    assert.equal(await f.panel.count(), 0);
  });
  await t.test('reduced motion skips both transitions and animations', async (t) => {
    const f = await setup(t, { reducedMotion: 'reduce' });
    await f.update(target);
    await f.frames();
    assert.equal(await f.panel.count(), 1);
    assert(!(await f.collapsed()));
    await f.update({});
    await f.panel.waitFor({ state: 'detached' });
    assert.deepEqual(await f.events(), []);
  });
});
