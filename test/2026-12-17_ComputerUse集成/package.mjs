// Functional smoke test with isolated Electron + Host data and a loopback model.
import { _electron } from 'playwright';
import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { createInterface } from 'node:readline';
import { createServer } from 'node:http';
import { json } from 'node:stream/consumers';
import { once } from 'node:events';
import { intersect } from '../../desktop-electron/src/computer-use/policy.js';
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import assert from 'node:assert/strict';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
import { checkSurround } from '../2026-12-18_电脑操作预览与状态/surround.mjs';
import {
  checkApplicationDock,
  checkGrant,
  fixtureClick,
  fixtureQuery
} from '../2026-12-18_应用控制输入栏审批/dock.mjs';
import {
  WireChecks,
  checkAlpha,
  watchContinuity,
  verifyContinuity,
  changedAfterIncrement
} from '../2026-12-18_电脑操作预览与状态/package-checks.mjs';
assert(process.argv[2]?.endsWith('Astrion Computer Use.app'), 'Pass the isolated preview build');
const platform = new Platform(resolve(process.argv[2], 'Contents/Resources/computer-use'));
const wire = new WireChecks();
const base = await mkdtemp(resolve('_experiments/cu-mac/package-'));
const home = join(base, 'home'),
  data = join(base, 'data'),
  profile = join(base, 'profile'),
  workspace = join(home, 'Astrion', 'Default');
await mkdir(workspace, { recursive: true });
const executablePath = resolve(process.argv[2], 'Contents/MacOS/Astrion Computer Use');
let agentCheck = 'cu-initial',
  astaCheck = 'cu-asta-off';
let screenRef, moved, disableDuringRequest;
let clicked;
let withImage = false,
  replay = false,
  astaPrefix = '';
let target,
  fixture,
  refWindow,
  media,
  stage = 0;
const server = createServer(async (req, res) => {
  // An HTTP chunk boundary can split a UTF-8 code point in a schema or prompt.
  const packet = await json(req);
  const names = (packet.tools || []).map((t) => t.function?.name);
  const tools = (packet.tools || []).filter((t) => t.function?.name === 'computer_use');
  const astaRequest = names.includes('send_message_to_user');
  const outputs = Object.fromEntries(
    (packet.messages || [])
      .filter((m) => m.role === 'tool' && m.tool_call_id.startsWith('cu-'))
      .map((m) => [m.tool_call_id, JSON.parse(m.content)])
  );
  const step = (id, action, args = {}) => ({
    index: 0,
    id,
    type: 'function',
    function: {
      name: 'computer_use',
      arguments: JSON.stringify({ action, arguments: args, intent: 'Check desktop' })
    }
  });
  if (names.length) wire.record(packet, astaRequest, tools, outputs);
  let call;
  if (!astaRequest && tools.length === 1 && !outputs[agentCheck]) call = step(agentCheck, 'status');
  else if (!astaRequest && tools.length === 1 && stage === 1) {
    if (!outputs['cu-list']) call = step('cu-list', 'list', fixtureQuery);
    else if (!outputs['cu-snap']) {
      const wins =
        outputs['cu-list'].apps
          ?.filter((a) => a.bundle_id === 'org.astrion.test.DriverComparison')
          .flatMap((a) => a.windows.filter((w) => w.title === 'AstrionBenchTarget')) || [];
      if (wins.length === 1 && target?.pid === fixture.pid) {
        refWindow = wins[0].window_ref;
        call = step('cu-snap', 'snapshot', { window_ref: refWindow, include_screenshot: true });
      }
    } else {
      media = outputs['cu-snap'];
      console.log(
        'image result',
        media.success,
        media.code,
        !!media.media_ref,
        !!media.screenshot_path
      );
    }
  }
  const image = (packet.messages || []).some(
    (m) =>
      Array.isArray(m.content) &&
      m.content.some(
        (part) =>
          part.type === 'image_url' && part.image_url.url.startsWith('data:image/png;base64,')
      )
  );
  if (image && outputs['cu-snap']) {
    if (stage === 1) withImage = true;
    else if (stage === 2) replay = true;
  }
  if (stage === 3 && tools.length && !names.includes('send_message_to_user')) {
    const button = media.elements.find((e) => e.label === 'Increment');
    if (!outputs['cu-click'] && button && target?.pid === fixture.pid)
      call = step('cu-click', 'click', { window_ref: refWindow, element_ref: button.element_ref });
    else clicked = outputs['cu-click'];
  }
  if (!astaRequest && tools.length === 1 && stage === 5) {
    if (!outputs['cu-move'])
      call = step('cu-move', 'control_window', {
        operation: 'move_to_display',
        target_display: screenRef,
        window_ref: refWindow
      });
    else moved = outputs['cu-move'];
  }
  if (!astaRequest && tools.length === 1 && stage === 6 && !outputs['cu-stop-1']) {
    await disableDuringRequest();
    call = [step('cu-stop-1', 'status'), { ...step('cu-stop-2', 'status'), index: 1 }];
  }
  if (astaRequest) {
    if (tools.length === 1 && !outputs[astaCheck]) call = step(astaCheck, 'status');
    else if (astaPrefix && outputs[astaCheck]?.success && target?.pid === fixture.pid) {
      call = fixtureClick(step, outputs, astaPrefix);
    }
    if (!call) {
      call = {
        index: 0,
        id: randomUUID(),
        type: 'function',
        function: {
          name: 'send_message_to_user',
          arguments: JSON.stringify({
            type: 'text',
            intent: 'Local fixture',
            text: 'Test ready',
            end_turn: true
          })
        }
      };
    }
  }
  const delta = call ? { tool_calls: [call].flat() } : { content: 'desktop smoke ok' };
  res.writeHead(200, { 'content-type': 'text/event-stream' });
  res.end(
    'data: ' +
      JSON.stringify({
        choices: [{ index: 0, delta, finish_reason: call ? 'tool_calls' : 'stop' }]
      }) +
      '\n\ndata: [DONE]\n\n'
  );
});
server.listen(0, '127.0.0.1');
await once(server, 'listening');
const env = { ...process.env };
for (const name of Object.keys(env))
  if (/^(ASTRION_|AGENT_|OPENAI_|ELECTRON_|WEB_)/.test(name)) delete env[name];
Object.assign(env, {
  HOME: home,
  ASTRION_COMPUTER_PREVIEW_ROOT: base,
  ASTRION_DESKTOP_DATA_ROOT: data,
  DATA_DIR: join(data, 'host/data'),
  LOGS_DIR: join(data, 'host/logs'),
  DEPLOY_CONFIG_DIR: join(data, 'config'),
  HOST_WORKSPACES_FILE: join(data, 'config/host_workspaces.json'),
  ASTRION_DESKTOP_INITIAL_WORKSPACE: workspace,
  ASTRION_DESKTOP_SETTINGS_FILE: join(base, 'rundata_settings.json'),
  ASTRION_ELECTRON_USER_DATA: profile,
  ASTRION_QUICK_SETTINGS_FILE: join(profile, 'quick-entry.json'),
  ASTRION_QUICK_DISCOVERY_FILE: join(profile, 'quick-entry-gateway.json'),
  SHELL: '/bin/sh',
  ASTRION_RUST_MODEL_ENDPOINT: `http://127.0.0.1:${server.address().port}/v1/chat/completions`,
  ASTRION_RUST_MODEL: 'fixture',
  ASTRION_MODEL_API_KEY: 'local-only'
});
async function until(read) {
  for (let i = 0; i < 120; i++) {
    const v = await read();
    if (v) return v;
    await wait(150);
  }
  throw Error('timeout');
}
let app;
try {
  await mkdir(profile, { recursive: true });
  await writeFile(join(profile, 'computer-use.json'), JSON.stringify({ animation: true }));
  await mkdir(env.DEPLOY_CONFIG_DIR, { recursive: true });
  const url = `http://127.0.0.1:${server.address().port}/v1`;
  await writeFile(
    join(env.DEPLOY_CONFIG_DIR, 'custom_models.json'),
    JSON.stringify({
      models: [
        {
          model_name: 'fixture',
          model_id: 'fixture',
          url,
          apikey: 'local-only',
          multimodal: 'image'
        }
      ]
    })
  );
  delete env.ASTRION_RUST_MODEL;
  delete env.ASTRION_RUST_MODEL_ENDPOINT;
  app = await _electron.launch({ executablePath, env, timeout: 20000 });
  const context = app.context();
  const pages = () => context.pages().filter((page) => page.url().startsWith('http://127.0.0.1:'));
  let main = await until(() => pages().find((page) => new URL(page.url()).pathname === '/new'));
  main.on('pageerror', (e) => console.log('pageerror', e.message.slice(0, 120)));
  const origin = new URL(main.url()).origin;
  await until(() =>
    main.evaluate(() =>
      Boolean(window.astrionComputer && document.querySelector('.chat-container'))
    )
  );
  const manage = (op, args = {}) =>
    main.evaluate(([name, params]) => window.astrionComputer.manage(name, params), [op, args]);
  const defaults = await manage('default');
  assert.equal(defaults.enabled, false);
  console.log('isolated view, default off');
  const catalog = await (await context.request.get(origin + '/api/personalization')).json();
  assert(catalog.skills_catalog.some((skill) => skill.id === 'computer-use'));
  console.log('skill discovered');
  const csrf = await (await context.request.get(origin + '/api/csrf-token')).json();
  const post = async (url, body) => {
    const r = await context.request.post(origin + url, {
      data: body,
      headers: { origin, 'x-csrf-token': csrf.token, 'x-astrion-workspace-id': 'default' }
    });
    const info = await r.json();
    if (!r.ok()) throw Error(`${r.status()} ${String(info.error).slice(0, 180)}`);
    return info.data || info;
  };
  const id = (
    await post('/api/conversations?workspace_id=default', {
      settings: {
        model_key: 'fixture',
        work_mode: 'execute',
        permission_mode: 'approval',
        execution_mode: 'sandbox',
        network_permission: 'restricted',
        run_mode: 'fast',
        thinking_mode: false,
        reasoning_effort: null
      }
    })
  ).conversation_id;
  assert(id);
  const scope = { workspace: 'default', conversation: id };
  const cmd = (op, args = {}) => manage(op, { ...scope, ...args });
  async function turn() {
    const task = await post('/api/tasks?workspace_id=default', {
      message: 'Only check desktop availability',
      conversation_id: id
    });
    const meta = await until(async () => {
      const r = await (
        await context.request.get(
          `${origin}/api/tasks/${task.task_id || task.id}?workspace_id=default`
        )
      ).json();
      return r.data && !['pending', 'running', 'queued'].includes(r.data.status) ? r.data : null;
    });
    console.log('task', stage, meta.status);
    assert(!['failed', 'cancelled'].includes(meta.status));
  }
  await turn();
  wire.check(false, [], { 'cu-initial': 'computer_disabled' });
  const tabKey = 'tab_computer_fixture';
  await post('/api/conversation-tabs/commands', {
    command_id: randomUUID(),
    action: 'open',
    payload: {
      key: tabKey,
      conversation_id: id,
      conversation_kind: 'agent',
      workspace_id: 'default'
    }
  });
  main = await until(() =>
    pages().find((page) => new URL(page.url()).searchParams.get('tab') === tabKey)
  );
  main.on('pageerror', (e) => console.log('pageerror', e.message.slice(0, 120)));
  main.setDefaultTimeout(7000);
  await main.locator('[data-tutorial="quick-menu-open"]').first().click();
  const toggle = main
    .locator('.quick-menu__item')
    .filter({ hasText: /电脑操作|Computer use/i })
    .first();
  await main.evaluate(() => {
    const dock = document.querySelector('.quick-dock');
    const motion = (window.dockEvents = { width: 0, card: 0 });
    dock.addEventListener('transitionend', (e) => {
      if (e.target === dock && e.propertyName === 'width') motion.width++;
    });
    dock.addEventListener('animationend', (e) => {
      if (e.target.matches('.cu-panel') && e.animationName === 'qd-window-in') motion.card++;
    });
  });
  await toggle.click();
  await until(async () => (await toggle.getAttribute('aria-pressed')) === 'true');
  await main.locator('.quick-menu .cu-create').waitFor();
  await main.keyboard.press('Escape');
  await until(async () => (await cmd('summary')).enabled);
  assert.equal((await cmd('summary')).enabled, true);
  agentCheck = 'cu-on';
  await turn();
  wire.check(false, ['on'], { 'cu-on': 'ok' });
  assert.equal(await main.locator('.quick-dock .cu-panel').count(), 0);
  assert.equal(await main.locator('.quick-dock--empty').count(), 1);
  assert.deepEqual(await main.evaluate(() => window.dockEvents), { width: 0, card: 0 });
  console.log('no card or expansion when enabled without a target');
  fixture = spawn(
    resolve('_experiments/cu-mac/AstrionBenchTarget.app/Contents/MacOS/AstrionBenchTarget')
  );
  const output = createInterface({ input: fixture.stdout })[Symbol.asyncIterator]();
  target = JSON.parse((await output.next()).value);
  assert.equal(target.pid, fixture.pid);
  const inv = await platform.native('inventory');
  const own = inv.apps.filter((a) => a.bundle === 'org.astrion.test.DriverComparison');
  assert.equal(own.length, 1);
  assert.equal(own[0].pid, target.pid);
  assert.equal(own[0].path, resolve('_experiments/cu-mac/AstrionBenchTarget.app'));
  assert(inv.windows.some((w) => w.id === target.window && w.pid === target.pid));
  const increment = async () => {
    fixture.stdin.write('increment\n');
    const updated = JSON.parse((await output.next()).value);
    assert.equal(updated.pid, fixture.pid);
    assert.equal(updated.count, target.count + 1);
    target = updated;
  };
  stage = 1;
  await turn();
  stage = 2;
  assert(media?.success && media.media_ref && media.screenshot_path);
  await turn();
  console.log('same-turn and later-turn image attachment', withImage, replay);
  assert(withImage && replay);
  await until(() =>
    main.evaluate(() => Boolean(document.querySelector('.cu-pip img')?.naturalWidth))
  );
  assert.equal((await cmd('summary')).current, refWindow);
  await main.locator('.quick-dock .cu-panel').waitFor();
  const reduce = await main.evaluate(() => matchMedia('(prefers-reduced-motion: reduce)').matches);
  if (!reduce) {
    await main.waitForFunction(() => window.dockEvents.width && window.dockEvents.card);
  }
  const events = await main.evaluate(() => window.dockEvents);
  const expected = reduce ? 0 : 1;
  assert.deepEqual(events, { width: expected, card: expected });
  console.log('first target dock motion', JSON.stringify(events));
  await checkAlpha(main);
  await checkSurround(main);
  stage = 3;
  const clickTurn = turn();
  await Promise.race([
    main.locator('.composer-approval-dock .approval-application').waitFor(),
    clickTurn.then(() => {
      throw Error('Expected a pending fixture permission request. ' + clicked?.code);
    })
  ]);
  await checkApplicationDock(main, scope, 1);
  await clickTurn;
  stage = 4;
  assert(clicked?.success, clicked?.code);
  fixture.stdin.write('state\n');
  const afterClick = JSON.parse((await output.next()).value);
  assert.equal(afterClick.count, target.count + 1);
  target = afterClick;
  console.log('per-conversation approval and animation acknowledgement with actual increment');
  await watchContinuity(main);
  const beforeDisplay = await platform.native('inventory');
  const created = await cmd('create', { width: 1280, height: 800, scale: 2 });
  assert(created.display, created.error);
  const ref = created.display.display_ref;
  try {
    await until(async () => (await cmd('summary')).displays.length === 1);
    await wait(400);
    await verifyContinuity(main);
    stage = 5;
    screenRef = ref;
    await turn();
    assert(moved?.display_verified, moved?.code);
    await cmd('open', { ref });
    await cmd('open', { ref });
    const count = await app.evaluate(
      ({ BrowserWindow }) =>
        BrowserWindow.getAllWindows().filter((w) =>
          w.webContents.getURL().endsWith('/display.html')
        ).length
    );
    assert.equal(count, 1);
    console.log('one read-only popout for two opens');
    const pop = await until(() =>
      context.pages().find((page) => page.url().endsWith('/display.html'))
    );
    await until(() => pop.evaluate(() => Boolean(document.querySelector('img')?.naturalWidth)));
    assert(await main.evaluate(() => !!document.querySelector('.cu-pip img')));
    console.log('both previews decoded');
    await main.locator('.cu-close').evaluate((button) => button.click());
    await until(async () => (await cmd('summary')).pip === false);
    await until(() => main.evaluate(() => !document.querySelector('.cu-pip')));
    assert(!pop.isClosed());
    await changedAfterIncrement(pop, 'img', increment);
    await changedAfterIncrement(pop, 'img', increment);
    assert((await cmd('pip', { value: true })).ok);
    await until(() => main.evaluate(() => !!document.querySelector('.cu-pip img')?.naturalWidth));
    await pop.close();
    await changedAfterIncrement(main, '.cu-pip img', increment);
    await changedAfterIncrement(main, '.cu-pip img', increment);
  } finally {
    const audit = async () => {
      const state = await platform.native('inventory');
      const ax = await platform.native('window_ids', {
        pid: fixture.pid,
        instance: own[0].instance
      });
      const onScreen = state.windows.filter(
        (row) => intersect(row.bounds, created.display.bounds) > 0
      );
      const parked = (row) =>
        !!beforeDisplay.windows.find(
          (w) =>
            w.id === row.id &&
            w.pid === row.pid &&
            !w.title &&
            !w.onScreen &&
            !beforeDisplay.screens.some((d) => intersect(w.bounds, d.bounds) > 0)
        );
      console.log(
        'return inventory',
        JSON.stringify(
          onScreen.map((row) => ({
            fixture: row.pid === fixture.pid,
            main: row.id === target.window,
            app: row.pid === app.process().pid,
            titled: !!row.title,
            on: row.onScreen,
            system: state.apps.find((a) => a.pid === row.pid)?.bundle?.startsWith('com.apple.'),
            astrion: state.apps.find((a) => a.pid === row.pid)?.bundle?.startsWith('com.astrion.'),
            existing: beforeDisplay.windows.some((w) => w.id === row.id && w.pid === row.pid),
            originallyHidden: beforeDisplay.windows.some(
              (w) => w.id === row.id && w.pid === row.pid && !w.onScreen && !w.title
            ),
            primary: !!state.screens.some((d) => d.primary && intersect(d.bounds, row.bounds) > 0),
            coverage: Math.round(
              (100 * intersect(row.bounds, created.display.bounds)) /
                (row.bounds.width * row.bounds.height)
            ),
            accessible: ax.windows.some((v) => v.id === row.id),
            parked: parked(row)
          }))
        )
      );
      const info = await cmd('summary');
      const managed = info.windows.filter((w) => w.intersects.includes(ref));
      console.log(
        'managed',
        managed.length,
        'fixture only',
        managed.every(
          (w) => w.app_ref === info.windows.find((x) => x.window_ref === refWindow)?.app_ref
        )
      );
      assert(
        onScreen.every(
          (row) =>
            row.pid === fixture.pid ||
            row.pid === app.process().pid ||
            (!row.onScreen &&
              !row.title &&
              (parked(row) ||
                state.apps.some((a) => a.pid === row.pid && a.bundle?.startsWith('com.apple.'))))
        ),
        'unexpected guest window'
      );
      const fixtureApp = info.windows.find((x) => x.window_ref === refWindow)?.app_ref;
      assert(
        managed.every((w) => w.app_ref === fixtureApp),
        'unexpected return target'
      );
    };
    await audit();
    const removed = await cmd('remove', { ref });
    if (!removed.verified) await audit();
    assert.equal(removed.verified, true, removed.error);
  }
  const pendingScreen = await cmd('create', { width: 1280, height: 800, scale: 1 });
  assert(pendingScreen.display?.scale === 1);
  assert((await cmd('open', { ref: pendingScreen.display.display_ref })).ok);
  stage = 6;
  disableDuringRequest = () => cmd('enabled', { value: false });
  await turn();
  assert.equal((await cmd('summary')).enabled, false);
  stage = 7;
  await turn();
  wire.check(false, ['on', 'off'], {
    'cu-stop-1': 'computer_disabled',
    'cu-stop-2': 'computer_disabled'
  });
  const go = async (page) => {
    await post('/api/conversation-tabs/commands', {
      command_id: randomUUID(),
      action: 'page',
      payload: { page }
    });
    return until(() => pages().find((p) => new URL(p.url()).pathname === page));
  };
  const settings = await go('/settings/computer');
  await settings.locator('.cu-settings [role="switch"]').first().waitFor({ timeout: 8000 });
  console.log('settings loaded');
  await checkGrant(settings, JSON.stringify([scope.workspace, scope.conversation]));
  assert.equal((await cmd('summary')).displays.length, 1);
  const removal = await context.request.delete(
    `${origin}/api/conversations/${id}?workspace_id=default`,
    {
      headers: { origin, 'x-csrf-token': csrf.token, 'x-astrion-workspace-id': 'default' }
    }
  );
  assert(removal.ok());
  await until(() =>
    app.evaluate(
      ({ BrowserWindow }) =>
        !BrowserWindow.getAllWindows().some((w) => w.webContents.getURL().endsWith('/display.html'))
    )
  );
  await until(async () => {
    const info = await settings.evaluate(() => window.astrionComputer.manage('settings', {}));
    return info.detached?.length === 0;
  });
  console.log('retained when disabled and released after deletion');
  const setup = await context.request.patch(origin + '/api/asta', {
    data: { enabled: true, notifications: false, model: 'fixture' },
    headers: { origin, 'x-csrf-token': csrf.token }
  });
  assert(setup.ok(), 'Asta initialization ' + setup.status());
  const getAsta = async () => (await context.request.get(origin + '/api/asta')).json();
  const asta = await until(async () => {
    const state = await getAsta();
    return state.welcomed && !state.running ? state : null;
  });
  wire.check(true, [], { 'cu-asta-off': 'computer_disabled' });
  astaCheck = 'cu-asta-on';
  const assistant = await go('/asta');
  assistant.setDefaultTimeout(9000);
  await assistant.locator('.asta-attach').click();
  await assistant
    .getByText(/开启电脑操作|Enable computer use/)
    .first()
    .click();
  await assistant.locator('.cu-asta').waitFor();
  const astaScope = { workspace: asta.workspace_id, conversation: asta.conversation_id };
  for (const choice of [0, 2]) {
    const current = await platform.native('inventory');
    const own = current.apps.filter((a) => a.bundle === fixtureQuery.app);
    assert.equal(own.length, 1);
    assert.equal(own[0].pid, fixture.pid);
    assert.equal(own[0].path, resolve('_experiments/cu-mac/AstrionBenchTarget.app'));
    assert(current.windows.some((w) => w.pid === fixture.pid && w.id === target.window));
    astaPrefix = choice === 0 ? 'cu-asta-deny' : 'cu-asta-always';
    const posted = await context.request.post(origin + '/api/asta/messages', {
      data: {
        message_id: randomUUID(),
        message: `Local fixture approval test ${choice}`,
        conversation_id: asta.conversation_id
      },
      headers: { origin, 'x-csrf-token': csrf.token }
    });
    assert(posted.ok());
    await checkApplicationDock(assistant, astaScope, choice, true);
    await until(() => wire.rows.findLast((row) => row.asta)?.results[`${astaPrefix}-click`]);
    await until(async () => !(await getAsta()).running);
    wire.check(true, ['on'], {
      'cu-asta-on': 'ok',
      [`${astaPrefix}-list`]: 'ok',
      [`${astaPrefix}-snap`]: 'ok',
      [`${astaPrefix}-click`]: choice === 0 ? 'application_denied' : 'ok'
    });
    fixture.stdin.write('state\n');
    const after = JSON.parse((await output.next()).value);
    assert.equal(after.pid, fixture.pid);
    assert.equal(after.count, target.count + (choice === 0 ? 0 : 1));
    console.log('Asta fixture counter change', after.count - target.count);
    target = after;
  }
  const finalSettings = await go('/settings/computer');
  await checkGrant(finalSettings, '*');
  await context.request.patch(origin + '/api/asta', {
    data: { enabled: false },
    headers: { origin, 'x-csrf-token': csrf.token }
  });
  console.log('isolated package smoke passed');
} finally {
  if (fixture) fixture.stdin.end('quit\n');
  if (app) {
    console.log(
      'pages',
      app
        .context()
        .pages()
        .map((p) => new URL(p.url()).pathname.split('/').at(-1))
    );
    await app.close();
  }
  server.closeAllConnections();
  server.close();
}
