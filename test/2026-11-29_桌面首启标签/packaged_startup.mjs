import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { resolve, join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { _electron } from 'playwright';

const appPath = resolve(process.argv[2] || 'desktop-electron/dist-rust/mac-arm64/Astrion.app');
const root = await mkdtemp(join(tmpdir(), 'astrion-startup-tab-'));
const data = join(root, 'data');
const config = join(data, 'config');
const home = join(root, 'home');
const workspace = join(home, 'Astrion', 'Default');
const profile = join(root, 'electron');
// Electron uses the workspace as the backend's cwd before Rust registers it.
await mkdir(workspace, { recursive: true });

const env = { ...process.env };
for (const key of [
  'ELECTRON_RUN_AS_NODE', 'ASTRION_DESKTOP_BACKEND', 'ASTRION_RUST_EXPERIMENT',
  'ASTRION_RUST_BACKEND_BIN', 'ASTRION_RUST_RESOURCE_ROOT', 'ASTRION_RUST_STATIC_ROOT',
  'ASTRION_RUST_MODEL_ENDPOINT', 'ASTRION_RUST_MODEL', 'ASTRION_MODEL_API_KEY'
]) delete env[key];
Object.assign(env, {
  HOME: home,
  ASTRION_DESKTOP_DATA_ROOT: data,
  DATA_DIR: join(data, 'host/data'),
  LOGS_DIR: join(data, 'host/logs'),
  DEPLOY_CONFIG_DIR: config,
  HOST_WORKSPACES_FILE: join(config, 'host_workspaces.json'),
  ASTRION_DESKTOP_INITIAL_WORKSPACE: workspace,
  ASTRION_DESKTOP_SETTINGS_FILE: join(root, 'rundata_settings.json'),
  ASTRION_QUICK_SETTINGS_FILE: join(profile, 'quick-entry.json'),
  ASTRION_QUICK_DISCOVERY_FILE: join(profile, 'quick-entry-gateway.json'),
  ASTRION_ELECTRON_USER_DATA: profile,
  SHELL: '/bin/sh'
});

async function waitFor(read, accept) {
  const deadline = Date.now() + 15000;
  do {
    const value = await read();
    if (accept(value)) return value;
    await delay(100);
  } while (Date.now() < deadline);
  assert.fail('Timed out waiting for the desktop to finish opening');
}

async function holdBackend() {
  const wrapper = join(root, 'wait-for-backend');
  const gate = join(root, 'start-backend');
  await writeFile(wrapper, '#!/bin/sh\nuntil [ -f "$ASTRION_TEST_GATE" ]; do sleep 0.05; done\nexec "$ASTRION_TEST_BINARY" "$@"\n', { mode: 0o700 });
  return {
    gate,
    env: {
      ASTRION_RUST_BACKEND_BIN: wrapper,
      ASTRION_TEST_GATE: gate,
      ASTRION_TEST_BINARY: join(appPath, 'Contents/Resources/runtime/rust/astrion-headless')
    }
  };
}

async function verifyStartupView(app) {
  const startup = await waitFor(() => app.evaluate(({ BaseWindow }) => {
    for (const window of BaseWindow.getAllWindows()) {
      if (!window.isVisible()) continue;
      const view = window.contentView.children.find((child) => {
        const url = child.webContents?.getURL();
        return url?.startsWith('file:') && new URL(url).pathname.endsWith('/dist/startup/index.html');
      });
      if (view) return { windowId: window.id, contentsId: view.webContents.id };
    }
    return null;
  }), Boolean);
  const frames = await app.evaluate(async ({ webContents }, id) => {
    const contents = webContents.fromId(id);
    const renderedApp = webContents.getAllWebContents().some((view) => {
      const url = view.getURL();
      return url && ['/chrome', '/new'].includes(new URL(url).pathname);
    });
    if (renderedApp) throw new Error('The main UI loaded before the backend was released');
    // Simulate the OS setting through Chromium, then sample real animation frames.
    const sample = `new Promise(resolve => {
      const frame = document.querySelector('.startup-avatar-frame');
      const values = [];
      function read() {
        values.push(frame.getAttribute('d'));
        if (values.length === 12) resolve(values);
        else requestAnimationFrame(read);
      }
      requestAnimationFrame(read);
    })`;
    contents.debugger.attach();
    try {
      const setMotion = value => contents.debugger.sendCommand('Emulation.setEmulatedMedia', {
        features: [{ name: 'prefers-reduced-motion', value }]
      });
      await setMotion('no-preference');
      const animated = await contents.executeJavaScript(sample);
      await setMotion('reduce');
      const reduced = await contents.executeJavaScript(sample);
      const avatarWidth = await contents.executeJavaScript(
        'document.querySelector(".startup-avatar-frame").getBoundingClientRect().width'
      );
      return { animated, reduced, avatarWidth };
    } finally {
      contents.debugger.detach();
    }
  }, startup.contentsId);
  assert.ok(frames.animated.every(Boolean));
  assert.ok(new Set(frames.animated).size > 1, 'The startup avatar should animate');
  assert.ok(frames.reduced.every(Boolean));
  assert.equal(new Set(frames.reduced).size, 1, 'Reduced motion should keep the startup avatar static');
  assert.ok(frames.avatarWidth >= 120, `The startup avatar outline is only ${frames.avatarWidth}px wide`);
  console.log(`Startup avatar outline width: ${frames.avatarWidth.toFixed(1)} px`);
  return startup;
}

async function verifyHistoryView(app) {
  const context = app.context();
  const findPage = (predicate) => waitFor(() => context.pages().find((page) => (
    page.url() && predicate(new URL(page.url()))
  )), Boolean);
  const chrome = await findPage((url) => url.pathname === '/chrome');
  const origin = new URL(chrome.url()).origin;
  const csrf = await (await context.request.get(`${origin}/api/csrf-token`)).json();
  const post = async (path, data) => {
    const response = await context.request.post(`${origin}${path}`, {
      data, headers: { 'x-csrf-token': csrf.token, 'x-astrion-workspace-id': 'default', origin }
    });
    const result = await response.json();
    assert(response.ok() && result.success, `${path} ${response.status()} ${JSON.stringify(result)}`);
    return result;
  };
  const { conversation_id: id } = await post('/api/runtime/sessions', {});
  const gate = Promise.withResolvers();
  const routePattern = `**/api/conversations/${id}/bootstrap*`;
  const todoTitle = 'Desktop history todo';
  const bodyText = 'Desktop history body';
  await context.route(routePattern, async (route) => {
    const response = await route.fetch();
    const json = await response.json();
    const history = Array.from({ length: 600 }, (_, index) => ({
      id: `fixture-${index}`,
      message_id: `fixture-${index}`,
      role: index % 2 === 0 ? 'user' : 'assistant',
      content: `**History item ${index + 1}**\n\n${'Synthetic conversation content. '.repeat(10)}`
    }));
    json.data.messages = [...history, { id: 'fixture-u', message_id: 'fixture-u', role: 'user', content: bodyText }];
    json.data.todo_list = { tasks: [{ index: 1, title: todoTitle, status: 'pending' }] };
    await gate.promise;
    await route.fulfill({ response, json });
  });
  try {
    const tabKey = 'tab_history_fixture';
    const outcome = await post('/api/conversation-tabs/commands', {
      command_id: randomUUID(), action: 'open',
      payload: { key: tabKey, conversation_id: id, conversation_kind: 'agent', workspace_id: 'default' }
    });
    assert.equal(outcome.state.active_key, tabKey);
    const history = await findPage((url) => url.searchParams.get('tab') === tabKey);
    history.setDefaultTimeout(10000);
    const opening = history.locator('.conversation-opening--content');
    await opening.waitFor();
    const cdp = await context.newCDPSession(history);
    const setMotion = (value) => cdp.send('Emulation.setEmulatedMedia', {
      features: [{ name: 'prefers-reduced-motion', value }]
    });
    await setMotion('reduce');
    await history.waitForFunction(() => document.querySelector('.conversation-opening__avatar')?.getAnimations().length === 0);
    const width = (await opening.locator('.conversation-opening__frame').boundingBox()).width;
    assert(width >= 120, `The history avatar outline is only ${width}px wide`);
    const box = await opening.boundingBox();
    assert.deepEqual(box, await history.locator('.chat-container').boundingBox());
    assert.equal(box.width, await history.evaluate(() => innerWidth));
    await chrome.locator('.chrome-tab-strip').waitFor();
    assert.equal(await history.locator('.quick-dock').evaluate((element) => getComputedStyle(element).display), 'none');
    await setMotion('no-preference');
    const avatar = '.conversation-opening__avatar';
    await history.waitForFunction((selector) => (
      document.querySelector(selector)?.getAnimations()[0]?.playState === 'running'
    ), avatar);
    const first = await history.locator(avatar).evaluate((element) => element.getAnimations()[0].currentTime);
    await history.waitForFunction(({ avatar, first }) => (
      document.querySelector(avatar)?.getAnimations()[0]?.currentTime > first
    ), { avatar, first });
    gate.resolve();
    await history.locator('.messages-area').getByText(bodyText, { exact: true }).waitFor();
    await history.locator('.quick-dock:not(.quick-dock--empty)').getByText(todoTitle, { exact: true }).waitFor();
    assert.equal(await opening.count(), 0);
    await cdp.detach();
    console.log(`Desktop history avatar outline: ${width.toFixed(1)} px. The full-width bounce hands off to 601 history messages and saved todo.`);
  } finally {
    gate.resolve();
    await context.unroute(routePattern);
  }
}

async function startup(expectedKey, { checkAnimation = false, checkHistory = false } = {}) {
  const backend = checkAnimation ? await holdBackend() : null;
  const app = await _electron.launch({
    executablePath: join(appPath, 'Contents/MacOS/Astrion'), env: { ...env, ...backend?.env }, timeout: 15000
  });
  try {
    const startupView = backend ? await verifyStartupView(app) : null;
    if (backend) await writeFile(backend.gate, '');
    const snapshot = await waitFor(() => app.evaluate(async ({ session, webContents }) => {
      const chrome = webContents.getAllWebContents().find((view) => {
        const url = view.getURL();
        return url && new URL(url).pathname === '/chrome';
      });
      if (!chrome) return null;
      const url = new URL('/api/conversation-tabs', chrome.getURL());
      const response = await session.defaultSession.fetch(url.href);
      return response.ok ? response.json() : null;
    }), (value) => value?.success);
    const snapshotReadyAt = Date.now();
    assert.equal(snapshot.tabs.length, 1, JSON.stringify(snapshot));
    const [tab] = snapshot.tabs;
    assert.equal(tab.kind, 'new');
    assert.equal(tab.conversation_kind, 'agent');
    assert.equal(tab.workspace_id, 'default');
    assert.equal(tab.conversation_id, '');
    assert.equal(tab.placement, 'main');
    assert.equal(snapshot.active_key, tab.key);
    if (expectedKey) assert.equal(tab.key, expectedKey);
    await waitFor(() => app.evaluate(async ({ webContents }, key) => {
      const view = webContents.getAllWebContents().find((contents) => {
        const url = contents.getURL();
        if (!url) return false;
        const location = new URL(url);
        return location.pathname === '/new' && location.searchParams.get('tab') === key;
      });
      return view?.executeJavaScript('Boolean(document.querySelector(".blank-hero-text")?.textContent?.trim())');
    }, tab.key), Boolean);
    if (startupView) {
      await waitFor(() => app.evaluate(({ BaseWindow, webContents }, { windowId, contentsId }) => {
        const window = BaseWindow.fromId(windowId);
        return window?.isVisible() && !webContents.fromId(contentsId) && window.contentView.children.some((child) => {
          const url = child.webContents?.getURL();
          return url && new URL(url).pathname === '/new';
        });
      }, startupView), Boolean);
      assert.ok(Date.now() - snapshotReadyAt < 7000, 'The first view should take over before the recovery timeout');
    }
    if (checkHistory) await verifyHistoryView(app);
    return tab.key;
  } finally {
    await app.close();
  }
}

try {
  const first = await startup(undefined, { checkAnimation: true });
  console.log('Cold start animates before backend readiness, respects reduced motion and hands off in the same window.');
  await startup(first);
  console.log('Fresh launch opens one active empty conversation. Restart restores the same tab.');

  const stateFile = join(data, 'host/data/conversation_tabs.json');
  const users = JSON.parse(await readFile(stateFile, 'utf8'));
  const state = Object.values(users).find((user) => user.active_key === first);
  assert.ok(state);
  Object.assign(state, { tabs: [], active_key: '', workspace_id: '', renderers: {} });
  await writeFile(stateFile, JSON.stringify(users));
  assert.notEqual(await startup(undefined, { checkHistory: true }), first);
  console.log('A saved empty tab list also opens a new conversation.');
} finally {
  await rm(root, { recursive: true });
}
