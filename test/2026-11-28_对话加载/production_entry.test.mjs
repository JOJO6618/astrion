import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { chromium } from 'playwright';

const root = new URL('../../', import.meta.url);
const read = (name) => readFile(new URL(name, root));
const manifest = JSON.parse(await read('static/dist/.vite/manifest.json'));
const { assemblies } = JSON.parse(await read('static/dist/.vite/entry-styles.json'));
const entry = `/static/dist/${manifest['static/src/main.ts'].file}`;
const html = (await read('static/index.html')).toString()
  .replace('/static/dist/assets/main.js', entry)
  .replace('/static/style.css', `/static/dist/${assemblies['/static/style.css']}`);
const origin = 'http://127.0.0.1:18321';
const first = '20261128_120000_001';
const second = '20261128_120000_002';
const third = '20261128_120000_003';
const opening = '.conversation-opening--content';
const openingText = '正在加载对话';
const defaultWorkspace = { workspace_id: 'default', name: 'Fixture', label: 'Fixture' };
const snapshot = (id) => {
  const message = { id: `${id}-u`, message_id: `${id}-u`, role: 'user', content: `Message ${id}` };
  const display = { messages: [], state: {}, task: null, next_event_idx: 0 };
  return {
    agent: { conversation_id: id, meta: { title: `Title ${id}` }, messages: [message], display },
    chat: {
      document: { id, title: `Title ${id}`, messages: [message], metadata: {
        model_key: 'fixture', network_enabled: false, chat: { latest_leaf_id: message.message_id, turns: [] }
      } },
      display
    }
  };
};
const fixtureIds = [first, second, third].map((id) => `conv_${id}`);
const conversations = fixtureIds.map((id) => ({ id, conversation_id: id, title: `Title ${id}` }));

async function fixture(t, browser, intercept, options = {}) {
  const { shell, ...contextOptions } = options;
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, ...contextOptions });
  t.after(() => context.close());
  const page = await context.newPage();
  page.setDefaultTimeout(4_000);
  const errors = [];
  page.on('pageerror', (error) => { errors.push(error.message); });
  if (shell) await page.addInitScript(shell);
  await page.route('**/*', async (route) => {
    const url = new URL(route.request().url());
    if (url.origin !== origin) return route.abort();
    const path = url.pathname;
    const json = (data, status = 200) => route.fulfill({ status, json: data });
    if (await intercept?.({ path, route, json })) return;
    if (route.request().isNavigationRequest()) return route.fulfill({ contentType: 'text/html', body: html });
    if (path.startsWith('/static/')) {
      const body = await read(path.slice(1)).catch(() => null);
      if (!body) return route.fulfill({ status: 404, body: '' });
      const contentType = path.endsWith('.js') ? 'text/javascript' : path.endsWith('.css') ? 'text/css' : undefined;
      return route.fulfill({ body, contentType });
    }
    if (path === '/api/workspace-view') return json({ success: true, data: { workspace: defaultWorkspace, draft_owner: 'fixture' } });
    const history = path.match(/^\/api\/(chat\/)?conversations\/(conv_[^/]+)(?:\/(bootstrap|presentation))?$/);
    if (history) return json({ success: true, data: snapshot(history[2])[history[1] ? 'chat' : 'agent'] });
    if (path === '/api/chat/settings') return json({ success: true, data: { settings: {}, models: [], username: 'fixture' } });
    if (path === '/api/csrf-token') return json({ success: true, token: 'fixture' });
    if (path === '/api/chat/conversations') return json({ success: true, data: conversations });
    if (path === '/api/conversations') return json({ success: true, data: { conversations } });
    if (path === '/api/host/workspaces') return json({ success: true, data: { workspaces: [defaultWorkspace] } });
    if (path === '/api/status') return json({ success: true, conversation: { current_id: `conv_${second}` } });
    if (path === '/api/health') return json({ status: 'ok' });
    return json({ success: true, data: {} });
  });
  return { page, errors, go: (path) => page.goto(origin + path, { waitUntil: 'commit' }) };
}

const text = (page, value) => page.getByText(value, { exact: true });
const message = (page, id = first) => page.locator('.messages-area').getByText(`Message conv_${id}`, { exact: true });
const pathNow = (page) => new URL(page.url()).pathname;
const frames = (page) => page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));

await test('production history loading', async (t) => {
  const browser = await chromium.launch();
  t.after(() => browser.close());

  await t.test('HTML displays a 48px avatar before the entry module for history only', async (t) => {
    const { page, go } = await fixture(t, browser, async ({ path, route }) => {
      if (path !== entry) return false;
      await route.abort();
      return true;
    });
    for (const path of [`/${first}`, `/conv_${first}`, `/import_${'a'.repeat(32)}`, `/chat/${first}`]) {
      await go(path);
      const label = page.locator('#initial-conversation-opening').getByText(openingText, { exact: true });
      await label.waitFor();
      assert.equal((await page.locator('#initial-conversation-opening svg').boundingBox()).height, 48);
    }
    for (const path of ['/new', '/chat/new', '/settings', '/schedules', '/git', '/workflows']) {
      await go(path);
      await page.locator('#initial-conversation-opening').waitFor({ state: 'attached' });
      assert.equal(await text(page, openingText).isVisible(), false, path);
    }
  });

  await t.test('new and independent pages render while startup requests are pending', async (t) => {
    const startup = Promise.withResolvers();
    t.after(() => startup.resolve());
    const { page, go } = await fixture(t, browser, async ({ path, route }) => {
      if (path !== '/api/conversation-tabs' && path !== '/api/workspace-view') return false;
      await startup.promise;
      await route.abort();
      return true;
    }, { shell: () => {
      window.__ASTRION_DESKTOP__ = true;
      window.astrionShell = {
        persistentSidebar: true,
        identity: async () => ({ key: 'startup', placement: 'main', visible: true })
      };
    } });
    for (const [path, selector] of [
      ['/settings', '.stg-shell'],
      ['/schedules', '.sch-planner'],
      ['/workflows', '.wf-shell'],
      ['/git', '.git-page'],
      ['/chat/new', '.blank-hero-text'],
      ['/new', '.blank-hero-text']
    ]) {
      await go(`${path}?tab=startup`);
      await page.locator(selector).waitFor();
      assert.equal(await text(page, openingText).isVisible(), false, path);
    }
  });

  await t.test('Git remains visible without a workspace', async (t) => {
    const { page, go } = await fixture(t, browser, async ({ path, json }) => {
      if (path !== '/api/workspace-view') return false;
      await json({ success: false, code: 'no_workspace' });
      return true;
    });
    const workspace = page.waitForResponse((response) => new URL(response.url()).pathname === '/api/workspace-view');
    await go('/git');
    await workspace;
    await frames(page);
    await page.locator('.git-page').waitFor();
    assert.equal(pathNow(page), '/git');
    assert.equal(await text(page, openingText).isVisible(), false);
  });

  await t.test('saved todo items display when the conversation snapshot commits', async (t) => {
    const todo = { tasks: [{ index: 1, title: 'Saved todo', status: 'pending' }] };
    const { page, go } = await fixture(t, browser, async ({ path, json }) => {
      if (path === `/api/conversations/conv_${first}/bootstrap`) {
        await json({ success: true, data: { ...snapshot(`conv_${first}`).agent, todo_list: todo } });
      } else if (path === '/api/todo-list') {
        await json({ success: true, data: todo });
      } else {
        return false;
      }
      return true;
    });
    await go(`/${first}`);
    await message(page).waitFor();
    await page.locator('.quick-dock:not(.quick-dock--empty) .qd-todo-item').getByText('Saved todo', { exact: true }).waitFor();
    assert.equal(await page.locator(opening).count(), 0);
  });

  for (const [kind, prefix, ending] of [['Agent', '', 'bootstrap'], ['Chat', '/chat', 'presentation']]) {
    const routePath = `${prefix}/${first}`;
    const historyPath = `/api${prefix}/conversations/conv_${first}/${ending}`;
    await t.test(`${kind} hands the first frame to the content area and removes it on commit`, async (t) => {
      const entryGate = Promise.withResolvers();
      const snapshotGate = Promise.withResolvers();
      const personalizationGate = Promise.withResolvers();
      t.after(() => { entryGate.resolve(); snapshotGate.resolve(); personalizationGate.resolve(); });
      const { page, go, errors } = await fixture(t, browser, async ({ path }) => {
        if (path === entry) await entryGate.promise;
        if (path === historyPath) await snapshotGate.promise;
        if (path === '/api/personalization') await personalizationGate.promise;
        return false;
      }, { reducedMotion: 'reduce' });
      await go(routePath);
      const initial = page.locator('#initial-conversation-opening svg');
      await initial.waitFor();
      const start = await initial.boundingBox();
      entryGate.resolve();
      const label = page.locator(`.chat-container ${opening}`).getByText(openingText, { exact: true });
      await label.waitFor();
      const avatar = page.locator(`${opening} svg`);
      const ready = await avatar.boundingBox();
      assert.equal(ready.height, 48);
      assert.equal(await text(page, openingText).count(), 1);
      assert.equal(await initial.count(), 0);
      assert(Math.abs(ready.x - start.x) <= 1 && Math.abs(ready.y - start.y) <= 1, `${kind} first-frame shift: ${JSON.stringify({ start, ready })}`);
      const frame = avatar.locator('.conversation-opening__frame');
      const still = await frame.getAttribute('d');
      await frames(page);
      assert.equal(await frame.getAttribute('d'), still);
      await page.emulateMedia({ reducedMotion: 'no-preference' });
      await page.waitForFunction(({ selector, still }) => document.querySelector(`${selector} .conversation-opening__frame`)?.getAttribute('d') !== still, { selector: opening, still });
      await page.emulateMedia({ reducedMotion: 'reduce' });
      await frames(page);
      assert.equal(await page.evaluate(() => matchMedia('(prefers-reduced-motion: reduce)').matches), true);
      assert.equal((await frame.getAttribute('d')).slice(0, 40), still.slice(0, 40));
      assert.equal(await frame.getAttribute('transform'), 'translate(100 165)');
      snapshotGate.resolve();
      await message(page).waitFor();
      assert.equal(await page.locator(opening).count(), 0);
      personalizationGate.resolve();
      assert.deepEqual(errors, []);
    });

    await t.test(`${kind} keeps the failed URL and retries the same history`, async (t) => {
      let fail = true;
      const { page, go, errors } = await fixture(t, browser, async ({ path, json }) => {
        if (!fail || path !== historyPath) return false;
        await json({ success: false, error: 'Fixture snapshot failure' }, 503);
        return true;
      });
      await go(routePath);
      await text(page, '对话加载失败').waitFor();
      assert.equal(pathNow(page), routePath);
      assert.equal(await text(page, openingText).count(), 0);
      fail = false;
      await page.locator(opening).getByRole('button', { name: '重试', exact: true }).click();
      await message(page).waitFor();
      assert.equal(pathNow(page), routePath);
      assert.equal(await page.locator(opening).count(), 0);
      assert.deepEqual(errors, []);
    });
  }

  for (const [kind, prefix, ending] of [['Agent', '', 'bootstrap'], ['Chat', '/chat', 'presentation']]) {
    await t.test(`${kind} keeps the latest switch and restores the previous conversation after failure`, async (t) => {
      const delayed = new Map([second, third].map((id) => [id, Promise.withResolvers()]));
      const requested = new Map([second, third].map((id) => [id, Promise.withResolvers()]));
      let fail = false;
      t.after(() => { for (const gate of delayed.values()) gate.resolve(); });
      const { page, go } = await fixture(t, browser, async ({ path, route, json }) => {
        for (const [id, gate] of delayed) {
          if (path !== `/api${prefix}/conversations/conv_${id}/${ending}`) continue;
          if (route.request().postDataJSON()?.release) return false;
          requested.get(id).resolve();
          await gate.promise;
          if (id === second && fail) {
            await json({ success: false, error: 'Fixture switch failure' }, 503);
            return true;
          }
        }
        return false;
      });
      await go(`${prefix}/${first}`);
      await message(page).waitFor();
      await page.locator('.conversation-sidebar-toggle').click();
      const select = (id) => page.locator('.conversation-item').getByText(`Title conv_${id}`, { exact: true }).click();
      await select(second);
      await requested.get(second).promise;
      await text(page, openingText).waitFor();
      await select(third);
      await requested.get(third).promise;
      delayed.get(second).resolve();
      await frames(page);
      assert.equal(await text(page, openingText).isVisible(), true);
      assert.equal(pathNow(page), `${prefix}/${first}`);
      delayed.get(third).resolve();
      await message(page, third).waitFor();
      assert.equal(pathNow(page), `${prefix}/${third}`);
      assert.equal(await message(page, second).count(), 0);
      fail = true;
      await select(second);
      await text(page, 'Fixture switch failure').waitFor();
      await message(page, third).waitFor();
      assert.equal(pathNow(page), `${prefix}/${third}`);
      assert.equal(await page.locator(opening).count(), 0);
    });
  }

  await t.test('Desktop shell visibility pauses animation and preserves the loaded view during sync', async (t) => {
    const bootstrapPath = `/api/conversations/conv_${first}/bootstrap`;
    const runningPath = `/api/conversations/conv_${first}/running-status`;
    const initial = Promise.withResolvers();
    const reload = Promise.withResolvers();
    const sync = Promise.withResolvers();
    const attached = Promise.withResolvers();
    let refresh = false;
    let requests = 0;
    let renderer;
    t.after(() => { initial.resolve(); sync.resolve(); });
    const tab = { key: 'history', kind: 'conv', conversation_id: `conv_${first}`, workspace_id: 'default', placement: 'main' };
    const tabs = () => ({ success: true, revision: 1, active_key: tab.key, tabs: [tab], renderers: renderer ? { [tab.key]: renderer } : {} });
    const { page, go, errors } = await fixture(t, browser, async ({ path, route, json }) => {
      if (path === '/api/conversation-tabs') { await json(tabs()); return true; }
      if (path === '/api/conversation-tabs/commands') {
        const call = route.request().postDataJSON();
        if (call.action === 'attach') renderer = call.payload.renderer_id;
        await json({ success: true, state: tabs() });
        if (call.action === 'attach') attached.resolve();
        return true;
      }
      if (path === runningPath && refresh) {
        refresh = false;
        await json({ success: true, data: { has_running_background_commands: true } });
        return true;
      }
      if (path === bootstrapPath) {
        requests++;
        if (requests === 1) await initial.promise;
        else if (requests === 2) { reload.resolve(); await sync.promise; }
      }
      return false;
    }, { shell: () => {
      let visibility;
      window.__ASTRION_DESKTOP__ = true;
      window.astrionShell = {
        persistentSidebar: true,
        identity: async () => ({ key: 'history', placement: 'main', visible: false }),
        onVisibility: (callback) => { visibility = callback; }
      };
      window.fixtureVisibility = (visible) => visibility({ visible });
    } });
    const desktopPath = `/${first}?tab=history&workspace_id=default`;
    await go(desktopPath);
    const avatarPath = page.locator(`${opening} .conversation-opening__frame`);
    await avatarPath.waitFor();
    await frames(page);
    assert.equal(await avatarPath.getAttribute('transform'), 'translate(100 165)');
    await page.evaluate(() => window.fixtureVisibility(true));
    await page.waitForFunction((selector) => !document.querySelector(`${selector} .conversation-opening__frame`)?.hasAttribute('transform'), opening);
    await page.evaluate(() => window.fixtureVisibility(false));
    const paused = await avatarPath.getAttribute('d');
    await frames(page);
    assert.equal(await avatarPath.getAttribute('d'), paused);
    initial.resolve();
    await message(page).waitFor();
    await attached.promise;
    refresh = true;
    await page.evaluate(() => window.fixtureVisibility(true));
    await reload.promise;
    assert.equal(await page.locator(opening).count(), 0);
    assert.equal(await message(page).isVisible(), true);
    const synced = page.waitForResponse((response) => new URL(response.url()).pathname === bootstrapPath);
    sync.resolve();
    await synced;
    assert.equal(await page.locator(opening).count(), 0);
    assert.equal(await message(page).isVisible(), true);
    assert.deepEqual(errors, []);
    await go(desktopPath);
    await message(page).waitFor();
    assert.equal(requests, 3);
  });

  await t.test('Chat can retry when settings fail before the snapshot begins', async (t) => {
    let fail = true;
    const { page, go } = await fixture(t, browser, async ({ path, json }) => {
      if (!fail || path !== '/api/chat/settings') return false;
      await json({ success: false, error: 'Fixture settings failure' }, 503);
      return true;
    });
    await go(`/chat/${first}`);
    await text(page, '对话加载失败').waitFor();
    assert.equal(pathNow(page), `/chat/${first}`);
    fail = false;
    await page.locator(opening).getByRole('button', { name: '重试', exact: true }).click();
    await message(page).waitFor();
  });
});
