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
const visual = '.conversation-opening__visual';
const visibleOpening = '.conversation-opening:visible';
const avatar = `${opening} .conversation-opening__avatar`;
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

async function assertCompositedBounce(page, checkBusyRenderer) {
  const cdp = await page.context().newCDPSession(page);
  let layers = [];
  cdp.on('LayerTree.layerTreeDidChange', (event) => { layers = event.layers ?? []; });
  try {
    const { root } = await cdp.send('DOM.getDocument');
    const selectors = ['avatar', 'outline', 'eyes', 'shadow'].map(
      (name) => `${opening} .conversation-opening__${name}`
    );
    const nodes = await Promise.all(selectors.map(async (selector) => {
      const { nodeId } = await cdp.send('DOM.querySelector', { nodeId: root.nodeId, selector });
      return (await cdp.send('DOM.describeNode', { nodeId })).node.backendNodeId;
    }));
    await cdp.send('LayerTree.enable');
    const pending = new Set(nodes);
    for (let attempt = 0; attempt < 10 && pending.size; attempt++) {
      await frames(page);
      for (const layer of layers) {
        if (!pending.has(layer.backendNodeId)) continue;
        const { compositingReasonIds } = await cdp.send('LayerTree.compositingReasons', { layerId: layer.layerId });
        if (compositingReasonIds.includes('ActiveTransformAnimation')) pending.delete(layer.backendNodeId);
      }
    }
    assert.equal(pending.size, 0, 'Chromium should composite all four animated layers');
    if (checkBusyRenderer) await assertCompositorTicksWhileBusy(page, cdp);
  } finally {
    await cdp.detach();
  }
}

async function assertCompositorTicksWhileBusy(page, cdp) {
  const events = [];
  const done = Promise.withResolvers();
  cdp.on('Tracing.dataCollected', ({ value }) => events.push(...value));
  cdp.once('Tracing.tracingComplete', done.resolve);
  await cdp.send('Tracing.start', { categories: 'cc,blink.user_timing', transferMode: 'ReportEvents' });
  try {
    await page.evaluate(() => {
      performance.mark('history-parse-start');
      const end = performance.now() + 250;
      while (performance.now() < end) {
        // Simulate a long, synchronous parse and display-state commit.
      }
      performance.mark('history-parse-end');
    });
  } finally {
    await cdp.send('Tracing.end');
    await done.promise;
  }
  const start = events.find(({ name }) => name === 'history-parse-start');
  const end = events.find(({ name }) => name === 'history-parse-end');
  assert(start && end, 'Trace should include the synchronous work interval');
  const inInterval = events.filter(({ pid, tid, ts }) => pid === start.pid && tid !== start.tid && ts > start.ts && ts < end.ts);
  assert(inInterval.filter(({ name }) => name === 'AnimationHost::TickAnimations').length >= 2,
    `Compositor should advance animation during main-thread work. Events: ${[...new Set(inInterval.map(({ name }) => name))].join(', ')}`);
}

async function assertSynchronizedBounce(canvas) {
  const layers = await canvas.evaluate((element) => {
    return Object.fromEntries(element.getAnimations({ subtree: true }).map((animation) => [
      animation.effect.target.classList[0],
      {
        startTime: animation.startTime,
        duration: animation.effect.getTiming().duration,
        frames: animation.effect.getKeyframes()
      }
    ]));
  });
  assert.equal(Object.keys(layers).length, 4);
  const body = layers['conversation-opening__avatar'];
  const outline = layers['conversation-opening__outline'];
  const eyes = layers['conversation-opening__eyes'];
  for (const layer of Object.values(layers)) {
    assert.equal(layer.startTime, body.startTime);
    assert.equal(layer.duration, body.duration);
    assert.deepEqual(layer.frames.map((frame) => frame.offset), body.frames.map((frame) => frame.offset));
  }
  const height = (frame) => Number(frame.transform.match(/, ([^)]+)\)$/)[1]);
  const squat = body.frames.reduce((lowest, frame) => height(frame) < height(lowest) ? frame : lowest);
  const atSquat = (layer) => layer.frames.find(({ offset }) => offset === squat.offset).transform;
  assert(height(squat) < 0.8 && squat.offset * body.duration < 160);
  assert.equal(atSquat(outline), 'rotate(0rad)', 'the flat side should align with maximum compression');
  assert.equal(atSquat(eyes), 'scaleY(0.15)', 'eyes should close during the same squash');
}

await test('production history loading', async (t) => {
  const browser = await chromium.launch();
  t.after(() => browser.close());

  await t.test('HTML displays the enlarged avatar before the entry module for history only', async (t) => {
    const { page, go } = await fixture(t, browser, async ({ path, route }) => {
      if (path !== entry) return false;
      await route.abort();
      return true;
    });
    for (const path of [`/${first}`, `/conv_${first}`, `/import_${'a'.repeat(32)}`, `/chat/${first}`]) {
      await go(path);
      const initial = page.locator('#initial-conversation-opening');
      await initial.waitFor();
      assert.equal((await initial.textContent()).trim(), '');
      assert.equal((await initial.locator(visual).boundingBox()).height, 240);
      assert((await initial.locator('.conversation-opening__frame').boundingBox()).width >= 120);
    }
    for (const path of ['/new', '/chat/new', '/settings', '/schedules', '/git', '/workflows']) {
      await go(path);
      await page.locator('#initial-conversation-opening').waitFor({ state: 'attached' });
      assert.equal(await page.locator(visibleOpening).count(), 0, path);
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
      assert.equal(await page.locator(visibleOpening).count(), 0, path);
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
    assert.equal(await page.locator(visibleOpening).count(), 0);
  });

  await t.test('the loading layer keeps its full width until the saved todo panel and history take over', async (t) => {
    const todo = { tasks: [{ index: 1, title: 'Saved todo', status: 'pending' }] };
    const gate = Promise.withResolvers();
    t.after(() => gate.resolve());
    const { page, go } = await fixture(t, browser, async ({ path, json }) => {
      if (path === `/api/conversations/conv_${first}/bootstrap`) {
        await gate.promise;
        await json({ success: true, data: { ...snapshot(`conv_${first}`).agent, todo_list: todo } });
      } else if (path === '/api/todo-list') {
        await json({ success: true, data: todo });
      } else {
        return false;
      }
      return true;
    });
    await go(`/${first}`);
    await page.locator(opening).waitFor();
    const dock = page.locator('.main-container > .quick-dock');
    assert.equal(await dock.evaluate((element) => getComputedStyle(element).display), 'none');
    await page.evaluate((selector) => {
      window.openingFrames = [];
      const sample = () => {
        const layer = document.querySelector(selector);
        const chat = document.querySelector('.chat-container').getBoundingClientRect();
        const main = document.querySelector('.main-container').getBoundingClientRect();
        if (!layer) {
          window.openingFrames.push({ chatRight: chat.right, mainRight: main.right });
          return;
        }
        const box = layer.getBoundingClientRect();
        window.openingFrames.push({ box: box.toJSON(), chat: chat.toJSON(), main: main.toJSON() });
        requestAnimationFrame(sample);
      };
      sample();
    }, opening);
    gate.resolve();
    await message(page).waitFor();
    await dock.getByText('Saved todo', { exact: true }).waitFor();
    await frames(page);
    assert.equal(await page.locator(opening).count(), 0);
    const samples = await page.evaluate(() => window.openingFrames);
    const committed = samples.pop();
    assert(samples.length > 0);
    for (const { box, chat, main } of samples) {
      assert.deepEqual(box, chat);
      assert.equal(box.right, main.right);
    }
    assert(committed.chatRight < committed.mainRight, 'the todo panel should occupy space on the first frame after loading');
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
      const initial = page.locator(`#initial-conversation-opening ${visual}`);
      await initial.waitFor();
      const start = await initial.boundingBox();
      entryGate.resolve();
      const layer = page.locator(`.chat-container ${opening}`);
      const canvas = layer.locator(visual);
      await canvas.waitFor();
      const ready = await canvas.boundingBox();
      const container = await layer.boundingBox();
      assert.equal(ready.height, 240);
      assert.equal(ready.width, start.width);
      assert.equal((await layer.textContent()).trim(), '');
      assert(Math.abs(ready.y + ready.height / 2 - (container.y + container.height / 2)) <= 1);
      assert.equal(await initial.count(), 0);
      assert(Math.abs(ready.x - start.x) <= 1 && Math.abs(ready.y - start.y) <= 1, `${kind} first-frame shift: ${JSON.stringify({ start, ready })}`);
      assert((await canvas.locator('.conversation-opening__frame').boundingBox()).width >= 120);
      const animationCount = () => canvas.evaluate((element) => element.getAnimations({ subtree: true }).length);
      assert.equal(await animationCount(), 0);
      await page.emulateMedia({ reducedMotion: 'no-preference' });
      await page.waitForFunction((selector) => document.querySelector(selector)?.getAnimations()[0]?.playState === 'running', avatar);
      const transform = await page.locator(avatar).evaluate((element) => getComputedStyle(element).transform);
      await page.waitForFunction(({ selector, transform }) => getComputedStyle(document.querySelector(selector)).transform !== transform, { selector: avatar, transform });
      await assertSynchronizedBounce(canvas);
      await assertCompositedBounce(page, kind === 'Agent');
      await page.emulateMedia({ reducedMotion: 'reduce' });
      await page.waitForFunction((selector) => document.querySelector(selector)?.getAnimations({ subtree: true }).length === 0, `${opening} ${visual}`);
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
      assert.equal(await page.locator(`${opening} ${visual}`).count(), 0);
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
      const animation = page.locator(`${opening} ${visual}`);
      await animation.waitFor();
      const canvas = await animation.elementHandle();
      await select(third);
      await requested.get(third).promise;
      delayed.get(second).resolve();
      await frames(page);
      assert.equal(await animation.isVisible(), true);
      assert(await canvas.evaluate((element) => element.isConnected), 'switching targets should preserve the animation');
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
    const movingAvatar = page.locator(avatar);
    await movingAvatar.waitFor();
    const waitForAnimation = (state) => page.waitForFunction(({ selector, state }) => (
      document.querySelector(selector)?.getAnimations()[0]?.playState === state
    ), { selector: avatar, state });
    await waitForAnimation('paused');
    await page.evaluate(() => window.fixtureVisibility(true));
    await waitForAnimation('running');
    await page.evaluate(() => window.fixtureVisibility(false));
    await waitForAnimation('paused');
    await frames(page);
    const animationTime = () => movingAvatar.evaluate((element) => element.getAnimations()[0].currentTime);
    const paused = await animationTime();
    await frames(page);
    assert.equal(await animationTime(), paused);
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
