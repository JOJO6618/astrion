#!/usr/bin/env node
/*
 * Real-Chromium driver for the new Astrion Remote presentation:
 *
 *   outer URL:  /d/<device-id>/<Host route>
 *   frame:      iframe#device-frame (real Host UI, normal /login, /new, ...)
 *
 * Phases:
 *   register - fresh Relay account creation through the real Relay UI, then
 *              logout; leaves a persistent profile with no session.
 *   full     - password login, two approved/online devices, Host password
 *              login in each device frame, Agent/Chat/Settings, refresh, new
 *              tab, and a full browser-process close/reopen.
 *
 * Input is synthetic fixture JSON on stdin.  No password, ticket, or cookie is
 * ever printed or passed on the command line.  The driver only uses loopback
 * origins supplied by the Python fixture.
 */
import { createHash, X509Certificate } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import path from 'node:path';

const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const startedAt = Date.now();
function stage(name) {
  console.error(`[iframe-web +${((Date.now() - startedAt) / 1000).toFixed(1)}s] ${name}`);
}
function fail(message) {
  throw new Error(message);
}

function inputValue() {
  const raw = readFileSync(0, 'utf8');
  if (!raw.trim()) fail('iframe_browser.mjs expects fixture JSON on stdin');
  try {
    return JSON.parse(raw);
  } catch (error) {
    fail(`fixture JSON is invalid: ${error.message}`);
  }
}

function certificatePem(file) {
  if (!file || !existsSync(file)) return null;
  const text = readFileSync(file, 'utf8');
  const blocks = text.match(/-----BEGIN CERTIFICATE-----[\s\S]*?-----END CERTIFICATE-----/g);
  return blocks && blocks.length ? blocks[0] : null;
}

function leafSpkiHash(input) {
  const candidates = [
    input.server_cert_file,
    input.server_cert,
    input.ca_file && path.join(path.dirname(input.ca_file), 'server.pem'),
    input.ca_file
  ].filter(Boolean);
  for (const file of candidates) {
    const pem = certificatePem(file);
    if (!pem) continue;
    try {
      const cert = new X509Certificate(pem);
      const spki = cert.publicKey.export({ type: 'spki', format: 'der' });
      return createHash('sha256').update(spki).digest('base64');
    } catch {
      // Try the next candidate.
    }
  }
  fail('could not read a server certificate for Chromium SPKI pinning');
}

function normalizeOrigin(value, label) {
  let parsed;
  try {
    parsed = new URL(value);
  } catch {
    fail(`${label} is not a URL`);
  }
  if (parsed.protocol !== 'https:' || parsed.pathname !== '/' || parsed.search || parsed.hash) {
    fail(`${label} must be a bare HTTPS origin`);
  }
  return parsed.origin;
}

function conversationSegment(id) {
  return String(id || '').replace(/^conv_/, '');
}

function resolveExecutable(input) {
  const candidates = [
    input.chromium_executable,
    process.env.ASTRION_CHROMIUM_EXECUTABLE,
    process.env.CHROME_PATH,
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    '/Applications/Chromium.app/Contents/MacOS/Chromium',
    '/usr/bin/google-chrome',
    '/usr/bin/chromium',
    '/usr/bin/chromium-browser',
    chromium.executablePath()
  ].filter(Boolean);
  return candidates.find((candidate) => existsSync(candidate));
}

function browserEnvironment() {
  const env = { ...process.env };
  for (const key of [
    'HTTP_PROXY',
    'HTTPS_PROXY',
    'ALL_PROXY',
    'http_proxy',
    'https_proxy',
    'all_proxy'
  ]) {
    delete env[key];
  }
  env.NO_PROXY = 'localhost,127.0.0.1,::1';
  env.no_proxy = env.NO_PROXY;
  return env;
}

function launchOptions(input, spki, executablePath) {
  return {
    headless: input.headless !== false,
    executablePath,
    chromiumSandbox: true,
    viewport: input.viewport || { width: 1280, height: 900 },
    locale: 'zh-CN',
    acceptDownloads: false,
    ignoreHTTPSErrors: false,
    env: browserEnvironment(),
    args: [
      `--ignore-certificate-errors-spki-list=${spki}`,
      '--host-resolver-rules=MAP localhost 127.0.0.1, MAP 127.0.0.1 127.0.0.1',
      '--no-proxy-server',
      '--disable-background-networking',
      '--disable-component-update',
      '--disable-default-apps',
      '--disable-sync',
      '--metrics-recording-only',
      '--no-first-run',
      '--no-default-browser-check',
      '--password-store=basic',
      '--use-mock-keychain'
    ]
  };
}

function formatRequestUrl(request) {
  try {
    return new URL(request.url());
  } catch {
    return null;
  }
}

function safeFrameUrl(request) {
  try {
    return request.frame()?.url() || null;
  } catch {
    return null;
  }
}

function installRequestGuard(context, relayOrigin, stats) {
  return context.route('**/*', async (route) => {
    const url = formatRequestUrl(route.request());
    if (!url || (url.protocol !== 'http:' && url.protocol !== 'https:')) {
      return route.continue();
    }
    if (url.origin === relayOrigin) {
      return route.continue();
    }
    stats.external_requests_blocked.push({
      origin: url.origin,
      host: url.host,
      path: url.pathname,
      type: route.request().resourceType()
    });
    return route.abort('blockedbyclient');
  });
}

function makeStats() {
  return {
    total_http: 0,
    child_frame_http: 0,
    external_requests_blocked: [],
    child_prefix_violations: [],
    outer_cross_device_paths: [],
    static_responses: [],
    static_failures: [],
    http_errors: [],
    child_frame_documents: []
  };
}

function trackPage(page, state, relayOrigin, stats, pageErrors, consoleErrors) {
  state.requests = [];
  page.on('request', (request) => {
    const url = formatRequestUrl(request);
    if (!url || (url.protocol !== 'http:' && url.protocol !== 'https:')) return;
    let child = false;
    try {
      const frame = request.frame();
      child = Boolean(frame && frame.parentFrame() !== null);
    } catch {
      // Some browser-generated requests have no frame.
    }
    const record = {
      origin: url.origin,
      host: url.host,
      path: url.pathname,
      search: url.search,
      method: request.method(),
      resource_type: request.resourceType(),
      child_frame: child,
      frame_url: safeFrameUrl(request)
    };
    state.requests.push(record);
    stats.total_http += 1;
    if (url.origin !== relayOrigin) {
      stats.external_requests_blocked.push({
        origin: url.origin,
        host: url.host,
        path: url.pathname,
        type: request.resourceType()
      });
      return;
    }
    if (child) {
      stats.child_frame_http += 1;
      const match = url.pathname.match(/^\/d\/([0-9a-f]{32})(?:\/|$)/);
      const own = state.deviceId ? `/d/${state.deviceId}` : null;
      if (request.resourceType() === 'document' && !match) {
        // The sandboxed frame document intentionally lives at the Host's normal
        // route (/login, /new, ...).  Only its subresources must be device-prefixed.
        stats.child_frame_documents.push({
          page: state.label,
          path: url.pathname,
          expected: own
        });
      } else if (!match) {
        stats.child_prefix_violations.push({
          page: state.label,
          path: url.pathname,
          expected: own,
          reason: 'child frame request is not under /d/<id>/'
        });
      } else if (own && match[1] !== state.deviceId) {
        stats.child_prefix_violations.push({
          page: state.label,
          path: url.pathname,
          expected: own,
          actual: `/d/${match[1]}`,
          reason: 'child frame requested another device prefix'
        });
      }
    }
    if (url.pathname.startsWith('/d/')) {
      const match = url.pathname.match(/^\/d\/([0-9a-f]{32})(?:\/|$)/);
      if (match && state.deviceId && match[1] !== state.deviceId) {
        stats.outer_cross_device_paths.push({
          page: state.label,
          path: url.pathname,
          expected: `/d/${state.deviceId}`
        });
      }
    }
  });

  page.on('response', (response) => {
    const url = formatRequestUrl(response.request());
    if (!url || url.origin !== relayOrigin) return;
    if (url.pathname.includes('/static/')) {
      const entry = {
        page: state.label,
        path: url.pathname,
        status: response.status(),
        type: response.request().resourceType()
      };
      stats.static_responses.push(entry);
      if (response.status() >= 400) stats.static_failures.push(entry);
    }
    if (response.status() >= 400) {
      stats.http_errors.push({
        page: state.label,
        method: response.request().method(),
        path: url.pathname,
        status: response.status(),
        resource_type: response.request().resourceType()
      });
    }
  });

  page.on('requestfailed', (request) => {
    const url = formatRequestUrl(request);
    if (!url || url.origin !== relayOrigin) return;
    if (url.pathname.includes('/static/')) {
      stats.static_failures.push({
        page: state.label,
        path: url.pathname,
        status: 'requestfailed',
        failure: request.failure()?.errorText || ''
      });
    }
  });

  page.on('pageerror', (error) => {
    pageErrors.push({
      page: state.label,
      message: String(error?.message || error).slice(0, 500)
    });
  });
  page.on('console', (message) => {
    if (message.type() !== 'error') return;
    consoleErrors.push({
      page: state.label,
      text: message.text().slice(0, 500)
    });
  });
}

function pageStateFor(page, states) {
  const found = states.find((state) => state.page === page);
  if (!found) fail('page was not registered with the request tracker');
  return found;
}

async function gotoRelay(page, origin, timeout) {
  await page.goto(origin, { waitUntil: 'domcontentloaded', timeout });
  await page.waitForSelector('#auth-form, #dashboard', { state: 'attached', timeout });
}

async function dashboardVisible(page) {
  return page
    .waitForFunction(
      () => {
        const node = document.querySelector('#dashboard');
        return Boolean(node && !node.hidden);
      },
      null,
      { timeout: 1_000 }
    )
    .then(() => true)
    .catch(() => false);
}

async function authVisible(page) {
  return page
    .waitForFunction(
      () => {
        const node = document.querySelector('#auth-form');
        return Boolean(node && !node.hidden);
      },
      null,
      { timeout: 1_000 }
    )
    .then(() => true)
    .catch(() => false);
}

async function waitDashboard(page, timeout) {
  await page.waitForFunction(
    () => {
      const node = document.querySelector('#dashboard');
      return Boolean(node && !node.hidden);
    },
    null,
    { timeout }
  );
}

async function waitAuth(page, timeout) {
  await page.waitForFunction(
    () => {
      const node = document.querySelector('#auth-form');
      return Boolean(node && !node.hidden);
    },
    null,
    { timeout }
  );
}

async function logoutRelay(page, timeout) {
  const button = page.locator('#logout');
  if (!(await button.isVisible().catch(() => false))) fail('Relay logout button is not visible');
  await button.click();
  await waitAuth(page, timeout);
}

async function registerAccount(page, input, timeout) {
  stage('register: open fresh Relay');
  await gotoRelay(page, input.relay_origin, timeout);
  if (await dashboardVisible(page)) {
    fail('register phase started with an existing Relay session; use a fresh profile');
  }
  await waitAuth(page, timeout);

  const invite = page.locator('#invite');
  if (!(await invite.isVisible().catch(() => false))) {
    stage('register: switch to invite registration');
    await page.locator('#mode').click();
  }
  await invite.waitFor({ state: 'visible', timeout });
  await page.locator('#name').fill(input.relay_account);
  await invite.fill(input.invite);
  await page.locator('#password').fill(input.relay_password);
  stage('register: submit password registration');
  await page.locator('#password-action').click();
  await waitDashboard(page, timeout);
  const deviceText = (await page.locator('#devices').innerText().catch(() => '')).trim();
  const registerResult = {
    ok: true,
    account_created: true,
    dashboard_visible: true,
    devices_before_pairing: await page.locator('#devices li').count(),
    devices_text: deviceText.slice(0, 300)
  };
  stage('register: log out to force the full phase to use password login');
  await logoutRelay(page, timeout);
  registerResult.logged_out = await authVisible(page);
  return registerResult;
}

async function loginRelay(page, input, timeout) {
  stage('full: open Relay login');
  await gotoRelay(page, input.relay_origin, timeout);
  if (await dashboardVisible(page)) {
    fail('full phase started already logged in; registration phase did not leave a clean profile');
  }
  await waitAuth(page, timeout);
  await page.locator('#name').fill(input.relay_account);
  await page.locator('#password').fill(input.relay_password);
  stage('full: submit password login');
  await page.locator('#password-action').click();
  await waitDashboard(page, timeout);
  return { password_login: true };
}

async function waitDeviceList(page, devices, timeout) {
  const names = devices.map((device) => device.name);
  await page.waitForFunction(
    ({ expected }) => {
      const rows = [...document.querySelectorAll('#devices li')];
      return expected.every((name) => rows.some((row) => (row.textContent || '').includes(name)));
    },
    { expected: names },
    { timeout }
  );
  return page.evaluate(({ expected }) => {
    const rows = [...document.querySelectorAll('#devices li')];
    return expected.map((name) => {
      const row = rows.find((item) => (item.textContent || '').includes(name));
      return { name, text: row ? (row.textContent || '').trim() : null };
    });
  }, { expected: names });
}

async function openDevice(page, device, input, timeout) {
  const state = pageStateFor(page, input.pageStates);
  state.deviceId = device.id;
  const row = page.locator('#devices li').filter({ hasText: device.name }).first();
  await row.waitFor({ state: 'visible', timeout });
  const button = row.getByRole('button', { name: /打开 Astrion/ }).first();
  await button.waitFor({ state: 'visible', timeout });
  stage(`device ${device.name}: click 打开 Astrion`);
  await button.click();
  const prefix = `/d/${device.id}`;
  await page.waitForURL(
    (url) => url.origin === input.relay_origin && (url.pathname === prefix || url.pathname.startsWith(`${prefix}/`)),
    { timeout }
  );
  stage(`device ${device.name}: outer path ${new URL(page.url()).pathname}`);
  const frameInfo = await waitForDeviceFrame(page, device, input, timeout);
  if (!['/login', '/new'].some((path) => frameInfo.frame_host_path === path || frameInfo.frame_host_path.startsWith(`${path}/`))) {
    fail(`device ${device.name}: first frame route is ${frameInfo.frame_host_path}, expected /login or /new`);
  }
  return frameInfo;
}

function framePathInfo(frameUrl, deviceId) {
  const url = new URL(frameUrl);
  const prefix = `/d/${deviceId}`;
  const hostPath = url.pathname.startsWith(prefix)
    ? url.pathname.slice(prefix.length) || '/'
    : url.pathname;
  return { url, hostPath };
}

async function waitForDeviceFrame(page, device, input, timeout) {
  const iframe = page.locator('#device-frame');
  await iframe.waitFor({ state: 'visible', timeout });
  const deadline = Date.now() + timeout;
  let frame = null;
  let lastUrl = '';
  while (Date.now() < deadline) {
    const handle = await iframe.elementHandle().catch(() => null);
    frame = handle ? await handle.contentFrame().catch(() => null) : null;
    if (frame) {
      lastUrl = frame.url();
      if (lastUrl && lastUrl !== 'about:blank') break;
    }
    await page.waitForTimeout(150);
  }
  if (!frame || !lastUrl || lastUrl === 'about:blank') {
    fail(`device ${device.name}: iframe#device-frame did not navigate (last=${lastUrl})`);
  }
  const { url, hostPath } = framePathInfo(lastUrl, device.id);
  if (url.origin !== input.relay_origin) {
    fail(`device ${device.name}: device frame origin ${url.origin} is not the Relay main origin`);
  }
  if (!hostPath.startsWith('/')) {
    fail(`device ${device.name}: device frame path is not a Host route: ${url.pathname}`);
  }
  await frame.waitForLoadState('domcontentloaded', { timeout }).catch(() => {});
  const sandbox = await iframe.getAttribute('sandbox');
  const referrerPolicy = await iframe.getAttribute('referrerpolicy');
  const tokens = new Set((sandbox || '').split(/\s+/).filter(Boolean));
  if (!tokens.has('allow-scripts') || !tokens.has('allow-forms') || !tokens.has('allow-downloads')) {
    fail(`device ${device.name}: iframe sandbox is missing required tokens: ${sandbox}`);
  }
  if (tokens.has('allow-same-origin')) {
    fail(`device ${device.name}: iframe must stay opaque, but allow-same-origin is present`);
  }
  if (referrerPolicy !== 'no-referrer') {
    fail(`device ${device.name}: iframe referrerpolicy is ${referrerPolicy}, expected no-referrer`);
  }
  const opaqueOrigin = await frame
    .evaluate(() => ({ location: location.origin, window: window.origin }))
    .catch((error) => ({ error: String(error?.message || error) }));
  if (opaqueOrigin.location !== 'null' || opaqueOrigin.window !== 'null') {
    fail(`device ${device.name}: iframe origin is not opaque: ${JSON.stringify(opaqueOrigin)}`);
  }
  const info = {
    frame,
    frame_url: url.href,
    frame_origin: url.origin,
    frame_path: url.pathname,
    frame_host_path: hostPath,
    outer_path: new URL(page.url()).pathname,
    iframe_src: await iframe.getAttribute('src').catch(() => null),
    iframe_sandbox: sandbox,
    iframe_referrerpolicy: referrerPolicy,
    frame_opaque_origin: true
  };
  stage(`device ${device.name}: iframe url=${info.frame_url} hostPath=${info.frame_host_path} opaque=true`);
  return info;
}

async function hostLoginIfNeeded(page, frameInfo, device, expectLogin, timeout) {
  const frame = frameInfo.frame;
  await frame.waitForFunction(
    () => {
      const password = document.querySelector('#password');
      const main = document.querySelector('.main-container');
      const app = document.querySelector('#app');
      const passwordVisible = Boolean(password && password.offsetParent !== null);
      const appReady = Boolean(app && app.children.length > 0);
      return passwordVisible || Boolean(main) || appReady;
    },
    null,
    { timeout }
  );
  const passwordVisible = await frame.locator('#password').isVisible().catch(() => false);
  if (passwordVisible) {
    if (!expectLogin) {
      fail(`device ${device.name}: Host login unexpectedly appeared after a session-preserving step`);
    }
    stage(`device ${device.name}: Host password login`);
    await frame.locator('#password').fill(device.host_password);
    const submit = frame.locator('form button[type="submit"]').first();
    await submit.waitFor({ state: 'visible', timeout });
    await submit.click();
    await frame.waitForFunction(
      () => {
        const password = document.querySelector('#password');
        const main = document.querySelector('.main-container');
        const app = document.querySelector('#app');
        return !password && Boolean(main) && Boolean(app && app.children.length > 0);
      },
      null,
      { timeout }
    );
  } else if (expectLogin) {
    fail(`device ${device.name}: first device entry did not show a Host password login`);
  }
  await frame.locator('.main-container').waitFor({ state: 'visible', timeout });
  return frameInfo;
}

async function navigateOuter(page, device, route, input, timeout, { allowLogin = false } = {}) {
  const path = `/d/${device.id}${route.startsWith('/') ? route : `/${route}`}`;
  stage(`device ${device.name}: navigate outer ${path}`);
  await page.goto(`${input.relay_origin}${path}`, { waitUntil: 'domcontentloaded', timeout });
  await page.waitForURL(
    (url) => url.origin === input.relay_origin && url.pathname === path,
    { timeout }
  );
  const frameInfo = await waitForDeviceFrame(page, device, input, timeout);
  if (frameInfo.frame_host_path !== route) {
    fail(`device ${device.name}: frame normal route is ${frameInfo.frame_host_path}, expected ${route}`);
  }
  return hostLoginIfNeeded(page, frameInfo, device, allowLogin, timeout);
}

async function waitExactMessage(frame, message, reply, timeout) {
  await frame.locator('.user-message').filter({ hasText: message }).first().waitFor({ state: 'visible', timeout });
  await frame.locator('.assistant-message').filter({ hasText: reply }).first().waitFor({ state: 'visible', timeout });
}

async function frameFromPage(page) {
  const handle = await page.locator('#device-frame').elementHandle().catch(() => null);
  return handle ? handle.contentFrame().catch(() => null) : null;
}

async function inspectAssets(frame) {
  return frame.evaluate(() => {
    const images = [...document.images];
    const icons = [...document.querySelectorAll('.icon')];
    const masked = icons.filter((element) => {
      const style = getComputedStyle(element);
      return style.maskImage !== 'none' || style.webkitMaskImage !== 'none';
    }).length;
    return {
      ready_state: document.readyState,
      app_children: document.querySelector('#app')?.childElementCount || 0,
      icon_elements: icons.length,
      masked_icons: masked,
      inline_svgs: document.querySelectorAll('svg').length,
      image_elements: images.length,
      broken_images: images.filter((image) => image.complete && image.naturalWidth === 0).length
    };
  });
}

async function inspectSettings(frame, timeout) {
  await frame.locator('.stg-shell').waitFor({ state: 'visible', timeout });
  await frame.locator('.stg-nav-pane').waitFor({ state: 'visible', timeout });
  const text = await frame.locator('.stg-shell').innerText();
  return { visible: true, sample: text.slice(0, 240) };
}

function assertNoOtherText(bodyText, otherDevice, label) {
  for (const value of [otherDevice.agent.message, otherDevice.agent.reply, otherDevice.chat.message, otherDevice.chat.reply]) {
    if (value && bodyText.includes(value)) {
      fail(`${label}: found another device's content: ${value}`);
    }
  }
}

async function checkDeviceContent(page, device, otherDevice, input, timeout, expectLogin) {
  const frameInfo = await waitForDeviceFrame(page, device, input, timeout);
  await hostLoginIfNeeded(page, frameInfo, device, expectLogin, timeout);
  const agentRoute = `/${conversationSegment(device.agent.conversation_id)}`;
  const agentFrame = await navigateOuter(page, device, agentRoute, input, timeout);
  await waitExactMessage(agentFrame.frame, device.agent.message, device.agent.reply, timeout);
  const agentBody = await agentFrame.frame.locator('body').innerText();
  assertNoOtherText(agentBody, otherDevice, `device ${device.name} agent`);

  const chatRoute = `/chat/${conversationSegment(device.chat.conversation_id)}`;
  const chatFrame = await navigateOuter(page, device, chatRoute, input, timeout);
  await waitExactMessage(chatFrame.frame, device.chat.message, device.chat.reply, timeout);
  const chatBody = await chatFrame.frame.locator('body').innerText();
  assertNoOtherText(chatBody, otherDevice, `device ${device.name} chat`);

  const settingsFrame = await navigateOuter(page, device, device.settings_route || '/settings/general', input, timeout);
  const settings = await inspectSettings(settingsFrame.frame, timeout);
  const assets = await inspectAssets(settingsFrame.frame);
  if (assets.icon_elements === 0 || assets.masked_icons === 0) {
    fail(`device ${device.name}: Settings page rendered no masked icons: ${JSON.stringify(assets)}`);
  }
  if (assets.broken_images > 0) {
    fail(`device ${device.name}: Settings page has broken images: ${JSON.stringify(assets)}`);
  }

  return {
    device_id: device.id,
    device_name: device.name,
    initial_frame_url: frameInfo.frame_url,
    initial_frame_host_path: frameInfo.frame_host_path,
    host_login_seen: expectLogin,
    agent: {
      route: agentRoute,
      frame_host_path: agentFrame.frame_host_path,
      outer_path: new URL(page.url()).pathname,
      message_visible: true,
      reply_visible: true,
      body_length: agentBody.length
    },
    chat: {
      route: chatRoute,
      frame_host_path: chatFrame.frame_host_path,
      outer_path: new URL(page.url()).pathname,
      message_visible: true,
      reply_visible: true,
      body_length: chatBody.length
    },
    settings: {
      route: device.settings_route || '/settings/general',
      frame_host_path: settingsFrame.frame_host_path,
      outer_path: new URL(page.url()).pathname,
      ...settings
    },
    assets,
    body_agent_has_other_content: agentBody.includes(otherDevice.agent.message),
    body_chat_has_other_content: chatBody.includes(otherDevice.chat.message)
  };
}

async function launchBrowser(input, options) {
  const context = await chromium.launchPersistentContext(input.profile_dir, options);
  const stats = input.stats;
  await installRequestGuard(context, input.relay_origin, stats);
  const pages = new Set();
  const attach = (page, label) => {
    if (pages.has(page)) return;
    pages.add(page);
    const state = { page, label, deviceId: null, requests: [] };
    input.pageStates.push(state);
    trackPage(page, state, input.relay_origin, stats, input.pageErrors, input.consoleErrors);
  };
  context.on('page', (page) => attach(page, `page-${pages.size + 1}`));
  const page = context.pages()[0] || (await context.newPage());
  attach(page, 'page-main');
  return { context, page, attach };
}

async function forceCloseBrowser(context, profileDir) {
  const outcome = { killed: false, method: 'context.close', pid: null, error: null };
  try {
    const browser = context.browser();
    if (!browser) throw new Error('persistent context has no browser handle');
    const session = await browser.newBrowserCDPSession();
    const { processInfo } = await session.send('SystemInfo.getProcessInfo');
    const main = processInfo.find((item) => item.type === 'browser') || processInfo[0];
    outcome.pid = main?.id || null;
    await session.detach().catch(() => {});
    if (!outcome.pid) throw new Error('browser process id was not reported');
    process.kill(outcome.pid, 'SIGKILL');
    outcome.killed = true;
    outcome.method = 'SIGKILL';
    await Promise.race([
      new Promise((resolve) => browser.once('disconnected', resolve)),
      new Promise((resolve) => setTimeout(resolve, 3_000))
    ]);
  } catch (error) {
    outcome.error = String(error?.message || error);
  }
  if (!outcome.killed) {
    try {
      execFileSync('pkill', ['-9', '-f', profileDir], { stdio: 'ignore' });
      outcome.killed = true;
      outcome.method = 'pkill -9 -f profile';
      await new Promise((resolve) => setTimeout(resolve, 1_000));
    } catch (error) {
      outcome.error = `${outcome.error ? `${outcome.error}; ` : ''}pkill: ${String(error?.message || error)}`;
    }
  }
  if (!outcome.killed) {
    await context.close().catch(() => {});
    outcome.method = 'context.close fallback';
  }
  return outcome;
}

async function phaseRegister(input) {
  const spki = leafSpkiHash(input);
  const executablePath = resolveExecutable(input);
  if (!executablePath) fail('no Chrome/Chromium executable found');
  const options = launchOptions(input, spki, executablePath);
  mkdirSync(input.profile_dir, { recursive: true });
  const stats = makeStats();
  input.stats = stats;
  input.pageStates = [];
  input.pageErrors = [];
  input.consoleErrors = [];
  let launched = null;
  try {
    launched = await launchBrowser(input, options);
    const result = await registerAccount(launched.page, input, input.timeout_ms);
    return {
      ok: true,
      phase: 'register',
      relay_origin: input.relay_origin,
      pinned_spki_sha256: spki,
      ...result,
      request_stats: stats,
      page_errors: input.pageErrors,
      console_errors: input.consoleErrors,
      elapsed_seconds: Math.round((Date.now() - startedAt) / 100) / 10
    };
  } finally {
    if (launched) await launched.context.close().catch(() => {});
  }
}

async function phaseFull(input) {
  const devices = input.devices;
  if (!Array.isArray(devices) || devices.length < 2) fail('full phase requires two devices');
  const spki = leafSpkiHash(input);
  const executablePath = resolveExecutable(input);
  if (!executablePath) fail('no Chrome/Chromium executable found');
  const options = launchOptions(input, spki, executablePath);
  mkdirSync(input.profile_dir, { recursive: true });
  const stats = makeStats();
  input.stats = stats;
  input.pageStates = [];
  input.pageErrors = [];
  input.consoleErrors = [];

  let launched = null;
  let reopened = null;
  const result = {
    ok: true,
    phase: 'full',
    relay_origin: input.relay_origin,
    pinned_spki_sha256: spki,
    login: null,
    device_list: [],
    devices: [],
    reload: null,
    new_tab: null,
    reopen: null,
    request_stats: stats,
    page_errors: input.pageErrors,
    console_errors: input.consoleErrors,
    elapsed_seconds: null
  };

  try {
    launched = await launchBrowser(input, options);
    const pageA = launched.page;
    result.login = await loginRelay(pageA, input, input.timeout_ms);
    result.device_list = await waitDeviceList(pageA, devices, input.timeout_ms);
    for (const row of result.device_list) {
      if (!/在线|online/i.test(row.text || '')) {
        fail(`Relay device ${row.name} is not shown online: ${row.text}`);
      }
    }

    const a = devices[0];
    const b = devices[1];
    stage(`device ${a.name}: first open`);
    const frameA = await openDevice(pageA, a, input, input.timeout_ms);
    await hostLoginIfNeeded(pageA, frameA, a, true, input.timeout_ms);

    stage(`device ${a.name}: browser back to device list`);
    await pageA.goBack({ waitUntil: 'domcontentloaded', timeout: input.timeout_ms });
    await waitDashboard(pageA, input.timeout_ms);
    stage(`device ${a.name}: browser forward back into the device`);
    await pageA.goForward({ waitUntil: 'domcontentloaded', timeout: input.timeout_ms });
    const forwardFrame = await waitForDeviceFrame(pageA, a, input, input.timeout_ms);
    await hostLoginIfNeeded(pageA, forwardFrame, a, false, input.timeout_ms);
    result.back_forward = {
      back_path: '/',
      forward_outer_path: new URL(pageA.url()).pathname,
      forward_frame_host_path: forwardFrame.frame_host_path,
      host_session_preserved: true
    };

    const aContent = await checkDeviceContent(pageA, a, b, input, input.timeout_ms, false);
    result.devices.push(aContent);

    stage(`device ${b.name}: new tab`);
    const pageB = await launched.context.newPage();
    launched.attach(pageB, 'page-device-b');
    await gotoRelay(pageB, input.relay_origin, input.timeout_ms);
    if (!(await dashboardVisible(pageB))) {
      fail('new tab did not retain the Relay account session');
    }
    const frameB = await openDevice(pageB, b, input, input.timeout_ms);
    await hostLoginIfNeeded(pageB, frameB, b, true, input.timeout_ms);
    const bContent = await checkDeviceContent(pageB, b, a, input, input.timeout_ms, false);
    result.devices.push(bContent);

    // Each device tab keeps exactly its own iframe origin/path and content.
    const aFrame = await frameFromPage(pageA);
    const bFrame = await frameFromPage(pageB);
    if (!aFrame || !bFrame) fail('one of the two device tabs lost its iframe');
    const aInfo = framePathInfo(aFrame.url(), a.id);
    const bInfo = framePathInfo(bFrame.url(), b.id);
    if (aInfo.hostPath.split('?')[0] !== bInfo.hostPath.split('?')[0] || aFrame.url() === bFrame.url()) {
      fail(`two device tabs did not converge on independent frame URLs: A=${aFrame.url()} B=${bFrame.url()}`);
    }
    assertNoOtherText(await aFrame.locator('body').innerText(), b, 'device A tab');
    assertNoOtherText(await bFrame.locator('body').innerText(), a, 'device B tab');

    stage('device A: refresh');
    await pageA.reload({ waitUntil: 'domcontentloaded', timeout: input.timeout_ms });
    const refreshedFrame = await waitForDeviceFrame(pageA, a, input, input.timeout_ms);
    await hostLoginIfNeeded(pageA, refreshedFrame, a, false, input.timeout_ms);
    const reloadRoute = `/${conversationSegment(a.agent.conversation_id)}`;
    const reloadFrame = await navigateOuter(pageA, a, reloadRoute, input, input.timeout_ms, { allowLogin: false });
    await waitExactMessage(reloadFrame.frame, a.agent.message, a.agent.reply, input.timeout_ms);
    result.reload = {
      route: reloadRoute,
      outer_path: new URL(pageA.url()).pathname,
      frame_host_path: reloadFrame.frame_host_path,
      no_host_login: true,
      content_visible: true
    };

    stage('device A: fresh tab deep link');
    const pageC = await launched.context.newPage();
    launched.attach(pageC, 'page-device-a-deeplink');
    pageStateFor(pageC, input.pageStates).deviceId = a.id;
    const deepRoute = `/${conversationSegment(a.agent.conversation_id)}`;
    const deepUrl = `${input.relay_origin}/d/${a.id}${deepRoute}`;
    await pageC.goto(deepUrl, { waitUntil: 'domcontentloaded', timeout: input.timeout_ms });
    const deepFrame = await waitForDeviceFrame(pageC, a, input, input.timeout_ms);
    if (deepFrame.frame_host_path !== deepRoute) {
      fail(`fresh tab frame route is ${deepFrame.frame_host_path}, expected ${deepRoute}`);
    }
    await hostLoginIfNeeded(pageC, deepFrame, a, false, input.timeout_ms);
    await waitExactMessage(deepFrame.frame, a.agent.message, a.agent.reply, input.timeout_ms);
    result.new_tab = {
      url: deepUrl,
      outer_path: new URL(pageC.url()).pathname,
      frame_host_path: deepFrame.frame_host_path,
      no_host_login: true,
      content_visible: true
    };
    await pageC.close().catch(() => {});

    const bookmarkRoute = `/${conversationSegment(a.agent.conversation_id)}`;
    const bookmarkUrl = `${input.relay_origin}/d/${a.id}${bookmarkRoute}`;
    stage(`full browser process SIGKILL (${input.profile_dir}); relaunch with same profile`);
    const forceStop = await forceCloseBrowser(launched.context, input.profile_dir);
    launched = null;
    stage(`reopen: direct bookmark ${bookmarkUrl}`);
    reopened = await launchBrowser(input, options);
    const rePage = reopened.page;
    pageStateFor(rePage, input.pageStates).deviceId = a.id;
    await rePage.goto(bookmarkUrl, { waitUntil: 'domcontentloaded', timeout: input.timeout_ms });
    const bookmarkFrame = await waitForDeviceFrame(rePage, a, input, input.timeout_ms);
    if (bookmarkFrame.frame_host_path !== bookmarkRoute) {
      fail(`bookmark frame route is ${bookmarkFrame.frame_host_path}, expected ${bookmarkRoute}`);
    }
    await hostLoginIfNeeded(rePage, bookmarkFrame, a, false, input.timeout_ms);
    await waitExactMessage(bookmarkFrame.frame, a.agent.message, a.agent.reply, input.timeout_ms);
    result.reopen = {
      force_stop: forceStop,
      bookmark_direct: {
        url: bookmarkUrl,
        outer_path: new URL(rePage.url()).pathname,
        frame_host_path: bookmarkFrame.frame_host_path,
        no_host_login: true,
        content_visible: true
      },
      relay_session_preserved: null,
      devices: []
    };

    await gotoRelay(rePage, input.relay_origin, input.timeout_ms);
    if (!(await dashboardVisible(rePage))) {
      fail('Relay session was lost after full browser process kill/reopen');
    }
    result.reopen.relay_session_preserved = true;
    for (const device of devices) {
      const reFrame = await openDevice(rePage, device, input, input.timeout_ms);
      await hostLoginIfNeeded(rePage, reFrame, device, false, input.timeout_ms);
      const route = `/${conversationSegment(device.agent.conversation_id)}`;
      const frameInfo = await navigateOuter(rePage, device, route, input, input.timeout_ms);
      await waitExactMessage(frameInfo.frame, device.agent.message, device.agent.reply, input.timeout_ms);
      result.reopen.devices.push({
        device_id: device.id,
        device_name: device.name,
        frame_host_path: frameInfo.frame_host_path,
        outer_path: new URL(rePage.url()).pathname,
        no_host_login: true,
        content_visible: true
      });
      if (device !== devices[devices.length - 1]) {
        await rePage.goto(input.relay_origin, { waitUntil: 'domcontentloaded', timeout: input.timeout_ms });
        await waitDashboard(rePage, input.timeout_ms);
      }
    }
    result.elapsed_seconds = Math.round((Date.now() - startedAt) / 100) / 10;
    return result;
  } finally {
    if (reopened) await reopened.context.close().catch(() => {});
    if (launched) await launched.context.close().catch(() => {});
  }
}

async function main() {
  const input = inputValue();
  input.relay_origin = normalizeOrigin(input.relay_origin, 'relay_origin');
  input.timeout_ms = Math.max(15_000, Number(input.timeout_seconds || 120) * 1000);
  if (!input.profile_dir) fail('profile_dir is required');
  if (input.phase === 'register') {
    const result = await phaseRegister(input);
    console.log(JSON.stringify(result, null, 2));
    return;
  }
  if (input.phase === 'full') {
    const result = await phaseFull(input);
    if (result.request_stats.external_requests_blocked.length) {
      fail(`external HTTP(S) requests were blocked: ${JSON.stringify(result.request_stats.external_requests_blocked.slice(0, 5))}`);
    }
    if (result.request_stats.child_prefix_violations.length) {
      fail(`device frame requests left their /d/<id>/ prefix: ${JSON.stringify(result.request_stats.child_prefix_violations.slice(0, 5))}`);
    }
    if (result.request_stats.outer_cross_device_paths.length) {
      fail(`a device tab touched another device prefix: ${JSON.stringify(result.request_stats.outer_cross_device_paths.slice(0, 5))}`);
    }
    if (result.request_stats.static_failures.length) {
      fail(`static resources failed: ${JSON.stringify(result.request_stats.static_failures.slice(0, 5))}`);
    }
    if (result.page_errors.length) {
      fail(`page errors were observed: ${JSON.stringify(result.page_errors.slice(0, 5))}`);
    }
    console.log(JSON.stringify(result, null, 2));
    return;
  }
  fail(`unknown phase: ${input.phase}`);
}

main().catch((error) => {
  console.error(`IFRAME BROWSER FAILED: ${error?.message || error}`);
  if (error?.stack) console.error(error.stack);
  process.exitCode = 1;
});
