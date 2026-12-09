// Asta 页面：消息列（.asta-flow）与输入栏（.asta-compose）左右边缘必须对齐。
// 窄窗口（形象回到顶部）下 messages-area 会命中全局移动端断点，曾把左右内边距
// 压成 12px，而 footer 仍是 24px/14px，导致消息列比输入栏左右各宽出几像素。
const { chromium } = require('playwright/test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const net = require('node:net');
const { spawn } = require('node:child_process');
const extras = require('../2026-12-09_Asta/ui_extras.cjs');

const repository = path.resolve(__dirname, '../..');
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));

async function freePort() {
  const server = net.createServer();
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const port = server.address().port;
  await new Promise(resolve => server.close(resolve));
  return port;
}

// 窄窗口覆盖形象置顶的整个宽度区间（dock 进入阈值 720）以及移动端断点两侧。
const VIEWPORTS = [
  { width: 390, height: 844 },
  { width: 480, height: 900 },
  { width: 540, height: 900 },
  { width: 600, height: 900 },
  { width: 601, height: 900 },
  { width: 640, height: 900 },
  { width: 700, height: 900 },
  { width: 719, height: 900 },
  { width: 760, height: 900 },
  { width: 900, height: 900 },
  { width: 1280, height: 900 }
];

function measure(page) {
  return page.evaluate(() => {
    const rect = selector => {
      const element = document.querySelector(selector);
      if (!element) return null;
      const r = element.getBoundingClientRect();
      return { left: r.left, right: r.right, width: r.width };
    };
    const scroll = document.querySelector('.asta-scroll');
    const scrollCss = getComputedStyle(scroll);
    const footerCss = getComputedStyle(document.querySelector('.asta-footer'));
    return {
      place: document.querySelector('.asta-shell').dataset.actorPlace,
      flow: rect('.asta-flow'),
      compose: rect('.asta-compose'),
      scrollPadding: [scrollCss.paddingLeft, scrollCss.paddingRight],
      footerPadding: [footerCss.paddingLeft, footerCss.paddingRight],
      gutter: scrollCss.scrollbarGutter,
      scrollbarWidthVar: getComputedStyle(document.querySelector('.asta-shell')).getPropertyValue('--asta-scrollbar-width').trim(),
      scrollbarTaken: scroll.offsetWidth - scroll.clientWidth
    };
  });
}

async function main() {
  const root = fs.mkdtempSync(path.join(__dirname, 'run-'));
  const project = path.join(root, 'project');
  const data = path.join(root, 'data');
  const config = path.join(root, 'config');
  for (const dir of [project, data, config, path.join(data, 'asta')]) fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(data, 'asta/state.json'), JSON.stringify({ default_root: project }));
  fs.writeFileSync(path.join(data, 'personalization.json'), JSON.stringify({ default_model: 'asta-ui-model', self_identify: 'Fixture Asta', enabled: true, send_shortcut: 'enter' }));
  extras.prepare(project, data, repository);

  const model = http.createServer(async (request, response) => {
    if (request.method !== 'POST') { response.writeHead(404).end(); return; }
    let raw = '';
    for await (const chunk of request) raw += chunk;
    const body = JSON.parse(raw);
    const last = body.messages.at(-1);
    if (last.role === 'tool') {
      response.writeHead(200, { 'content-type': 'text/event-stream' });
      response.end(`data: ${JSON.stringify({ choices: [{ index: 0, delta: {}, finish_reason: 'stop' }], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 } })}\n\ndata: [DONE]\n\n`);
      return;
    }
    const call = { intent: '回复用户', type: 'text', text: 'Narrow window fixture reply that is long enough to wrap inside the message column.' };
    response.writeHead(200, { 'content-type': 'text/event-stream' });
    response.end(`data: ${JSON.stringify({ choices: [{ index: 0, delta: { tool_calls: [{ index: 0, id: 'fixture-1', type: 'function', function: { name: 'send_message_to_user', arguments: JSON.stringify(call) } }] }, finish_reason: null }] })}\n\ndata: ${JSON.stringify({ choices: [{ index: 0, delta: {}, finish_reason: 'tool_calls' }], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 } })}\n\ndata: [DONE]\n\n`);
  });
  await new Promise(resolve => model.listen(0, '127.0.0.1', resolve));

  fs.writeFileSync(path.join(config, 'host_workspaces.json'), JSON.stringify({ auto_default_workspace: true, default_workspace_id: 'asta-ui-fixture', workspaces: [{ id: 'asta-ui-fixture', label: 'Asta UI fixture', path: project, is_default: true }] }));
  fs.writeFileSync(path.join(config, 'custom_models.json'), JSON.stringify({ models: [{ model_name: 'asta-ui-model', model_id: 'fixture', url: `http://127.0.0.1:${model.address().port}`, apikey: 'synthetic' }] }));

  const origin = `http://127.0.0.1:${await freePort()}`;
  const env = { ...process.env, ASTRION_IGNORE_DOTENV: '1', ASTRION_RESOURCE_ROOT: repository, DEPLOY_CONFIG_DIR: config, HOST_WORKSPACES_FILE: path.join(config, 'host_workspaces.json') };
  for (const key of ['ASTRION_DESKTOP_VERSION', 'ASTRION_DESKTOP_BROWSER_TOKEN_FD', 'ASTRION_DESKTOP_BRIDGE_PORT']) delete env[key];
  const log = fs.openSync(path.join(root, 'host.log'), 'w');
  const child = spawn(path.join(repository, 'backend-rust/target/debug/astrion-headless'), ['--web', '--workspace', project, '--data-dir', data, '--static-root', path.join(repository, 'static'), '--port', new URL(origin).port], { cwd: repository, env, stdio: ['ignore', log, log] });
  fs.closeSync(log);

  let browser;
  try {
    let ready = false;
    for (let i = 0; i < 100; i++) {
      assert.equal(child.exitCode, null, fs.readFileSync(path.join(root, 'host.log'), 'utf8'));
      try { ready = (await fetch(`${origin}/api/csrf-token`)).ok; } catch {}
      if (ready) break;
      await delay(100);
    }
    assert.ok(ready, 'host did not start');

    browser = await chromium.launch({ headless: true, channel: 'chrome' });
    const context = await browser.newContext({ locale: 'zh-CN', viewport: { width: 1280, height: 900 } });
    const token = (await (await context.request.get(`${origin}/api/csrf-token`)).json()).token;
    assert.equal((await context.request.post(`${origin}/host-login`, { headers: { 'X-CSRF-Token': token }, data: {} })).status(), 200);
    await extras.configure(context, origin, 'asta-ui-model');

    const page = await context.newPage();
    await page.goto(`${origin}/asta`);
    await page.getByRole('button', { name: '启用 Asta', exact: true }).click();
    await page.getByText('Narrow window fixture reply', { exact: false }).waitFor({ timeout: 20000 });

    const evidence = [], mismatches = [];
    for (const viewport of VIEWPORTS) {
      await page.setViewportSize(viewport);
      await delay(400); // 等 ResizeObserver 写入 --asta-scrollbar-width 与形象位置
      const value = await measure(page);
      const leftDelta = value.flow.left - value.compose.left;
      const rightDelta = value.flow.right - value.compose.right;
      evidence.push({ viewport, leftDelta, rightDelta, ...value });
      if (Math.abs(leftDelta) > 0.5 || Math.abs(rightDelta) > 0.5) {
        mismatches.push(`${viewport.width}px（${value.place}）：消息列比输入栏左 ${leftDelta.toFixed(2)}px 右 ${rightDelta.toFixed(2)}px`);
      }
    }
    fs.writeFileSync(path.join(root, 'rail-width.json'), JSON.stringify(evidence, null, 2));
    assert.deepEqual(mismatches, [], mismatches.join('\n'));
    console.log(`Asta rail width matches composer across ${VIEWPORTS.length} viewports. Evidence: ${path.relative(repository, root)}`);
  } catch (error) {
    fs.writeFileSync(path.join(root, 'failure.txt'), error.stack || String(error));
    throw error;
  } finally {
    await browser?.close();
    if (child.exitCode === null) {
      const exited = new Promise(resolve => child.once('exit', resolve));
      child.kill('SIGTERM');
      await Promise.race([exited, delay(5000)]);
      if (child.exitCode === null) child.kill('SIGKILL');
    }
    model.closeAllConnections();
    await new Promise(resolve => model.close(resolve));
  }
}

main().catch(error => { console.error(error); process.exitCode = 1; });
