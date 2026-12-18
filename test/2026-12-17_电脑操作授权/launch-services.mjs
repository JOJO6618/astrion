// Use only a freshly launched test profile and its random local test port.
import { chromium } from 'playwright';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { randomUUID } from 'node:crypto';
import { mkdir, mkdtemp, readFile, realpath } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';

const root = await realpath(
  await mkdtemp(resolve('_experiments/cu-mac/cu-launch-Application Support-'))
);
await mkdir(join(root, 'home/Astrion/Default'), { recursive: true });
const child = spawn('_experiments/cu-mac/LaunchPreview', [resolve(process.argv[2]), root], {
  stdio: ['pipe', 'pipe', 'inherit']
});
const terminated = once(child, 'exit');
child.stdout.on('data', (chunk) => process.stdout.write(chunk));
async function until(fn, label, attempts = 200) {
  for (let i = 0; i < attempts; i++) {
    if (child.exitCode !== null) throw Error('Preview exited early');
    const result = await fn();
    if (result) return result;
    await wait(100);
  }
  throw Error(label);
}
let browser;
try {
  const port = await until(async () => {
    const value = await readFile(join(root, 'profile', 'DevToolsActivePort'), 'utf8').catch(
      () => null
    );
    return Number(value?.split('\n')[0]);
  }, 'No automation endpoint in the isolated profile');
  // Only attach once the isolated desktop has completed session priming.
  const started = Date.now();
  await until(
    async () =>
      await readFile(join(root, 'profile', 'backend-port.json'), 'utf8').then(
        () => true,
        () => false
      ),
    'No primed desktop backend within startup deadline',
    670
  );
  console.log('isolated session ready after', Date.now() - started, 'ms');
  await wait(450);
  browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`, { timeout: 10000 });
  const context = browser.contexts()[0];
  const findPage = (name) =>
    context
      .pages()
      .find((p) => p.url().startsWith('http://127.0.0.1:') && new URL(p.url()).pathname === name);
  const main = await until(
    () => findPage('/new') || findPage('/chrome') || findPage('/quick'),
    'No preview page'
  );
  const origin = new URL(main.url()).origin;
  await until(async () => {
    const ready = await context.request.get(origin + '/api/conversation-tabs');
    return ready.ok();
  }, 'Isolated session not ready');
  const csrf = await (await context.request.get(origin + '/api/csrf-token')).json();
  const response = await context.request.post(origin + '/api/conversation-tabs/commands', {
    data: { command_id: randomUUID(), action: 'page', payload: { page: '/settings/computer' } },
    headers: { origin, 'x-csrf-token': csrf.token, 'x-astrion-workspace-id': 'default' }
  });
  assert(response.ok());
  const settings = await until(() => findPage('/settings/computer'), 'No preview settings');
  await settings.locator('[data-cu-permission=ax]').waitFor({ timeout: 8000 });
  const state = await settings.evaluate(() => window.astrionComputer.manage('permissions', {}));
  for (const [kind, key] of [
    ['ax', 'accessibility'],
    ['screen', 'screen_recording']
  ]) {
    assert.equal(typeof state[key], 'boolean');
    const expected = state[key] ? /^(已授权|Granted)$/ : /^(未授权|Not granted)$/;
    const row = settings.locator(`[data-cu-permission=${kind}]`);
    const status = await until(async () => {
      const value = await row.locator('[role=status]').innerText({ timeout: 2000 });
      return expected.test(value) && value;
    }, 'label does not match native probe');
    assert.equal(await row.locator('button').isDisabled(), state[key]);
    console.log('LaunchServices', key, state[key], status);
  }
} finally {
  const urls = browser
    ?.contexts()
    .flatMap((c) => c.pages().map((p) => new URL(p.url()).pathname.split('/').at(-1)));
  console.log('preview routes', urls);
  await browser?.close();
  child.stdin.end();
  const [status] = await terminated;
  assert.equal(status, 0);
}
