// Functional checks inside the signed preview. Intercept only the external
// System Settings URL. The native panel and its parent-bundle check stay real.
import { _electron } from 'playwright';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdir, mkdtemp, realpath } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import {
  previewName,
  previewEnvironment
} from '../../desktop-electron/src/computer-use/preview-profile.js';

const executablePath = join(resolve(process.argv[2]), 'Contents/MacOS', previewName);
const root = await mkdtemp(resolve('_experiments/cu-mac/permissions-'));
const home = join(root, 'home');
const workspace = join(home, 'Astrion/Default');
await mkdir(workspace, { recursive: true });
const env = { ...process.env };
for (const key of Object.keys(env)) {
  if (/^(ASTRION_|AGENT_|OPENAI_|ELECTRON_|WEB_)/.test(key)) delete env[key];
}
Object.assign(env, {
  HOME: home,
  SHELL: '/bin/sh',
  ASTRION_COMPUTER_PREVIEW_ROOT: root,
  ASTRION_DESKTOP_INITIAL_WORKSPACE: workspace
});
async function until(read, message) {
  for (let n = 0; n < 120; n++) {
    const value = await read();
    if (value) return value;
    await wait(100);
  }
  throw Error(message);
}
const app = await _electron.launch({ executablePath, env, timeout: 25000 });
try {
  const context = app.context();
  const page = (name) =>
    context
      .pages()
      .find((p) => p.url().startsWith('http://127.0.0.1:') && new URL(p.url()).pathname === name);
  const main = await until(() => page('/new'), 'missing desktop');
  const identity = await app.evaluate(
    ({ app }, keys) => ({
      name: app.name,
      profile: app.getPath('userData'),
      env: Object.fromEntries(keys.map((k) => [k, process.env[k]]))
    }),
    Object.keys(previewEnvironment(root))
  );
  assert.equal(identity.name, previewName);
  assert.equal(await realpath(identity.profile), await realpath(join(root, 'profile')));
  assert.deepEqual(identity.env, previewEnvironment(root));
  console.log('isolated signed preview profile and gateway');
  await main.waitForFunction(() => !!window.astrionComputer);
  assert.equal(
    (await main.evaluate(() => window.astrionComputer.manage('permissions', {}))).code,
    'settings_required'
  );
  const origin = new URL(main.url()).origin;
  const csrf = await (await context.request.get(origin + '/api/csrf-token')).json();
  const post = await context.request.post(origin + '/api/conversation-tabs/commands', {
    data: { command_id: randomUUID(), action: 'page', payload: { page: '/settings/general' } },
    headers: { origin, 'x-csrf-token': csrf.token, 'x-astrion-workspace-id': 'default' }
  });
  assert(post.ok());
  const settings = await until(() => page('/settings/general'), 'missing settings');
  const errors = [];
  settings.on('pageerror', (e) => errors.push(e.message));
  await settings
    .locator('.cu-settings [role=switch]')
    .first()
    .waitFor({ state: 'attached', timeout: 10000 });
  const status = await settings.evaluate(() => window.astrionComputer.manage('permissions', {}));
  assert.equal(typeof status.accessibility, 'boolean');
  assert.equal(typeof status.screen_recording, 'boolean');
  console.log('native helper preflight via managed settings', JSON.stringify(status));
  await app.evaluate(({ ipcMain, shell }) => {
    const handler = ipcMain._invokeHandlers.get('computer:manage');
    const state = (globalThis.cuTest = {
      urls: [],
      checks: 0,
      ready: [],
      results: [],
      mode: 'slow'
    });
    shell.openExternal = async (url) => {
      state.urls.push(url);
    };
    ipcMain.removeHandler('computer:manage');
    ipcMain.handle('computer:manage', async (event, op, args) => {
      if (op === 'permissions') {
        state.checks++;
        if (state.mode === 'slow') return new Promise((resolve) => state.ready.push(resolve));
        if (state.mode === 'error') return { success: false, error: 'synthetic query failure' };
        return { accessibility: state.mode === 'ax', screen_recording: state.mode === 'screen' };
      }
      const result = await handler(event, op, args);
      if (op === 'privacy') state.results.push(result);
      return result;
    });
  });
  const nav = (label) =>
    settings
      .locator('button.stg-nav-item')
      .filter({ hasText: label })
      .first()
      .click({ timeout: 5000 });
  const row = (kind) => settings.locator(`[data-cu-permission=${kind}]`);
  const statusText = (kind) => row(kind).locator('[role=status]').innerText({ timeout: 3000 });
  const action = (kind) => row(kind).locator('button');
  await settings.evaluate(() => {
    window.cuOriginal = document.querySelector('.cu-settings');
  });
  await nav(/电脑操作|computer use/i);
  await until(
    async () => await app.evaluate(() => globalThis.cuTest.ready.length),
    'expected pending native query'
  );
  const intact = () =>
    settings.evaluate(() => {
      const section = document.querySelector('.cu-settings');
      return (
        section === window.cuOriginal &&
        section.querySelectorAll('.stg-card').length >= 3 &&
        section.querySelectorAll('[data-cu-permission]').length === 2 &&
        !!section.querySelector('[role=switch]')
      );
    });
  assert(await intact());
  assert.match(await statusText('ax'), /检查中|Checking/i);
  await nav(/快捷对话|quick chat/i);
  await nav(/电脑操作|computer use/i);
  assert(await intact());
  await app.evaluate(() => {
    const state = globalThis.cuTest;
    state.mode = 'ax';
    state.ready.pop()({ accessibility: true, screen_recording: false });
    for (const finish of state.ready) finish({ accessibility: false, screen_recording: true });
    state.ready = [];
  });
  await until(
    async () => /已授权|^Granted$/i.test(await statusText('ax')),
    'stale probe overrode the latest permission'
  );
  assert.match(await statusText('screen'), /未授权|Not granted/i);
  assert(await action('ax').isDisabled());
  console.log('no unmount or empty cards during deferred permission check and tab changes');
  const refresh = async (mode) => {
    await app.evaluate((_electron, value) => {
      globalThis.cuTest.mode = value;
    }, mode);
    await settings.evaluate(() => window.dispatchEvent(new Event('focus')));
  };
  await refresh('error');
  await until(
    async () => /尚未确认|Not checked/i.test(await statusText('screen')),
    'failed check presented as denied'
  );
  assert(await intact());
  await refresh('screen');
  await until(async () => /未授权|Not granted/i.test(await statusText('ax')), 'no focus refresh');
  assert(await action('screen').isDisabled());
  assert.match(await statusText('screen'), /已授权|^Granted$/i);
  console.log('granted, denied, unknown, focus refresh and disabled controls');
  for (const [index, kind] of ['ax', 'screen'].entries()) {
    await refresh('none');
    await action(kind).click({ timeout: 5000 });
    const result = await until(
      () => app.evaluate((_e, n) => globalThis.cuTest.results[n], index),
      'native panel did not return'
    );
    assert(result.ok, JSON.stringify(result));
  }
  assert.deepEqual(
    await app.evaluate(() => globalThis.cuTest.urls),
    ['Accessibility', 'ScreenCapture'].map(
      (pane) => 'x-apple.systempreferences:com.apple.preference.security?Privacy_' + pane
    )
  );
  assert.deepEqual(errors, []);
  console.log('both native panels acknowledged current app path and expected Settings URL');
  console.log('PASSED');
} finally {
  await app.close();
}
