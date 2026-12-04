#!/usr/bin/env node
/*
 * Isolated Chromium acceptance for Astrion Remote's "close the device page,
 * reopen it from the Relay" path.
 *
 * The parent MobileWebCheck fixture owns the live Host/Relay/TLS processes and
 * passes synthetic credentials plus already-real conversation IDs on stdin:
 *
 *   {
 *     "relay_origin": "https://localhost:PORT",
 *     "relay_account": "...", "relay_password": "...",
 *     "host_origin": "http://127.0.0.1:PORT", "host_password": "...",
 *     "device_id": "...", "device_origin": "https://d-<id>.localhost:PORT",
 *     "ca_file": ".../tls/ca.pem",           // optional server_cert_file
 *     "view": "..." (the Python client's current view, informational),
 *     "workspace_id": "default",
 *     "conversation_id": "conv_...",         // real Agent conversation
 *     "message": "...", "reply": "...",     // Agent display landmarks
 *     "model_key": "mobile-e2e",             // used only to create Chat
 *     "profile_dir": ".../browser-profile",
 *     "ticket_url": "..."                    // informational; the UI is used
 *   }
 *
 * This script never starts or stops the Host/Relay and never touches personal
 * browser profiles, HOME, or external services.  It uses the Relay UI exactly
 * as a user would: password login, click "打开 Astrion", and on the reopened
 * page click the same button again.  The persistent Chromium profile is kept
 * between the two close/reopen cycles so the Relay device cookie survives while
 * the page/browser process is destroyed.
 */
import { createHash, randomUUID, X509Certificate } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';

const require = createRequire(import.meta.url);

function readStdin() {
  return new Promise((resolve, reject) => {
    let data = '';
    process.stdin.setEncoding('utf8');
    process.stdin.on('data', (chunk) => {
      data += chunk;
    });
    process.stdin.on('end', () => resolve(data));
    process.stdin.on('error', reject);
  });
}

function fail(message) {
  throw new Error(message);
}

const startedAt = Date.now();
function stage(name) {
  // Keep diagnostics on stderr so the final stdout stays one JSON object.
  console.error(`[browser-reopen +${((Date.now() - startedAt) / 1000).toFixed(1)}s] ${name}`);
}

function parseInput() {
  let value;
  try {
    value = JSON.parse(process.argv[2] || '');
  } catch {
    try {
      value = JSON.parse(process.env.ASTRION_BROWSER_REOPEN_INPUT || '');
    } catch {
      value = null;
    }
  }
  if (!value || typeof value !== 'object') return null;
  return value;
}

async function loadInput() {
  const inline = parseInput();
  if (inline) return inline;
  const raw = await readStdin();
  if (!raw.trim()) fail('browser_reopen.mjs expects fixture JSON on stdin');
  try {
    return JSON.parse(raw);
  } catch (error) {
    fail(`fixture JSON on stdin is invalid: ${error.message}`);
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
  if (parsed.protocol !== 'https:') fail(`${label} must be HTTPS`);
  if (parsed.pathname !== '/' || parsed.search || parsed.hash) {
    fail(`${label} must be a bare origin`);
  }
  return parsed.origin;
}

function conversationSegment(id) {
  return String(id || '').replace(/^conv_/, '');
}

function localHostname(hostname) {
  const h = hostname.toLowerCase();
  return h === 'localhost' || h === '127.0.0.1' || h === '::1' || h.endsWith('.localhost');
}

function installRequestGuard(context, allowed, external) {
  return context.route('**/*', async (route) => {
    const url = route.request().url();
    let parsed;
    try {
      parsed = new URL(url);
    } catch {
      return route.continue();
    }
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
      return route.continue();
    }
    if (localHostname(parsed.hostname) && allowed.has(parsed.hostname.toLowerCase())) {
      return route.continue();
    }
    external.push({
      host: parsed.host,
      path: parsed.pathname,
      type: route.request().resourceType()
    });
    return route.abort('blockedbyclient');
  });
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

function resolveExecutable(chromium, input) {
  const candidates = [
    input.chromium_executable,
    process.env.ASTRION_CHROMIUM_EXECUTABLE,
    process.env.CHROME_PATH,
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    '/usr/bin/google-chrome',
    '/usr/bin/chromium',
    '/usr/bin/chromium-browser',
    chromium.executablePath()
  ].filter(Boolean);
  return candidates.find((candidate) => existsSync(candidate));
}

function launchOptions(input, spki, executablePath) {
  return {
    headless: input.headless !== false,
    executablePath,
    chromiumSandbox: true,
    viewport: { width: 390, height: 844 },
    locale: 'zh-CN',
    acceptDownloads: false,
    ignoreHTTPSErrors: false,
    env: browserEnvironment(),
    args: [
      `--ignore-certificate-errors-spki-list=${spki}`,
      '--host-resolver-rules=MAP *.localhost 127.0.0.1, MAP localhost 127.0.0.1',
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

async function waitForLoginOrApp(page, timeout) {
  await page
    .waitForSelector('#password, .main-container, #auth-form, #dashboard', {
      state: 'attached',
      timeout
    })
    .catch(() => {});
}

async function ensureHostLoggedIn(page, passwordValue, timeout) {
  await page.waitForLoadState('domcontentloaded', { timeout }).catch(() => {});
  await waitForLoginOrApp(page, timeout);

  const password = page.locator('#password');
  let loginVisible =
    (await password.isVisible().catch(() => false)) || page.url().includes('/login');
  if (loginVisible) {
    await password.waitFor({ state: 'visible', timeout });
    await page.waitForFunction(
      () => {
        const input = document.querySelector('#password');
        return input && !input.disabled;
      },
      null,
      { timeout }
    );
    await password.fill(passwordValue);
    const submit = page.locator('form button[type="submit"]').first();
    await submit.waitFor({ state: 'visible', timeout });
    await page.waitForFunction(
      () => {
        const button = document.querySelector('form button[type="submit"]');
        return button && !button.disabled;
      },
      null,
      { timeout }
    );
    await submit.click();
    await page.waitForURL((url) => !url.pathname.startsWith('/login'), { timeout });
    loginVisible = page.url().includes('/login');
    if (loginVisible) {
      const error = await page
        .locator('.auth-error, [role="alert"]')
        .first()
        .innerText()
        .catch(() => '');
      fail(`Host login did not leave /login${error ? `: ${error}` : ''}`);
    }
  }

  await page.waitForFunction(
    () => {
      const app = document.querySelector('#app');
      return app && app.children.length > 0 && !document.querySelector('#password');
    },
    null,
    { timeout }
  );
}

async function ensureRelayDashboard(page, origin, account, password, timeout) {
  await page.goto(origin, { waitUntil: 'domcontentloaded', timeout });
  await page.waitForSelector('#auth-form, #dashboard', { timeout });
  const dashboard = page.locator('#dashboard');
  if (await dashboard.isVisible().catch(() => false)) return;

  await page.fill('#name', account);
  await page.fill('#password', password);
  await page.click('#password-action');
  await page.waitForSelector('#dashboard:not([hidden])', { timeout });
  await page.waitForFunction(
    () => {
      const list = document.querySelector('#devices');
      return list && list.textContent && list.textContent.trim().length > 0;
    },
    null,
    { timeout }
  );
}

async function ensureRelayDashboardWithoutLogin(page, origin, timeout, label) {
  stage(`${label}: Relay dashboard must survive relaunch`);
  await page.goto(origin, { waitUntil: 'domcontentloaded', timeout });
  await page.waitForFunction(
    () => {
      const dashboard = document.querySelector('#dashboard');
      const account = document.querySelector('#account');
      return (dashboard && !dashboard.hidden) || (account && !account.hidden);
    },
    null,
    { timeout }
  );
  if (
    await page
      .locator('#account')
      .isVisible()
      .catch(() => false)
  ) {
    fail(`${label}: Relay session was lost; login form appeared after browser relaunch`);
  }
  await page.waitForFunction(
    () => {
      const dashboard = document.querySelector('#dashboard');
      return dashboard && !dashboard.hidden;
    },
    null,
    { timeout }
  );
}

async function assertHostSessionPreserved(page, timeout, label) {
  stage(`${label}: Host session must survive relaunch`);
  await page.waitForLoadState('domcontentloaded', { timeout }).catch(() => {});
  await page.waitForFunction(
    () => {
      const app = document.querySelector('#app');
      const password = document.querySelector('#password');
      return location.pathname.startsWith('/login') || password || (app && app.children.length > 0);
    },
    null,
    { timeout }
  );
  if (
    page.url().includes('/login') ||
    (await page
      .locator('#password')
      .isVisible()
      .catch(() => false))
  ) {
    fail(`${label}: Host session was lost; login form appeared after browser relaunch`);
  }
  await page.waitForFunction(
    () => {
      const app = document.querySelector('#app');
      return app && app.children.length > 0 && !document.querySelector('#password');
    },
    null,
    { timeout }
  );
}

async function findOpenButton(page, deviceName, timeout) {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    let row = null;
    if (deviceName) {
      const named = page.locator('#devices li').filter({ hasText: deviceName });
      if ((await named.count()) > 0) row = named.first();
    }
    if (!row) {
      const rows = page.locator('#devices li');
      if ((await rows.count()) === 1) row = rows.first();
    }
    if (row) {
      const button = row.getByRole('button', { name: '打开 Astrion' });
      if ((await button.count()) > 0 && (await button.isVisible().catch(() => false))) {
        return button;
      }
    }
    const all = page.getByRole('button', { name: '打开 Astrion' });
    if ((await all.count()) === 1 && (await all.isVisible().catch(() => false))) {
      return all.first();
    }
    await page.waitForTimeout(500);
  }
  fail('Relay UI never exposed an enabled "打开 Astrion" button');
}

async function openDeviceFromRelay(page, deviceOrigin, deviceName, timeout, label) {
  stage(`${label}: find "打开 Astrion"`);
  const button = await findOpenButton(page, deviceName, timeout);
  const claim = page.waitForResponse(
    (response) => {
      try {
        const url = new URL(response.url());
        return (
          url.origin === deviceOrigin &&
          url.pathname === '/.astrion/claim' &&
          response.request().method() === 'POST'
        );
      } catch {
        return false;
      }
    },
    { timeout }
  );
  stage(`${label}: click device ticket`);
  await button.click();
  const response = await claim;
  const status = response.status();
  stage(`${label}: claim HTTP ${status}, wait for Host landing`);
  if (status !== 200) {
    fail(`Relay ticket claim returned HTTP ${status}`);
  }
  // Do not read response.json(): open.js reads the claim and immediately
  // location.replace('/'), so Chromium may discard the response body before
  // Playwright can retrieve it.  The real view is written by open.js into this
  // device origin's sessionStorage before the navigation; the resume marker is
  // intentionally transient because restoreRemoteConversation removes it.
  await page.waitForURL(
    (url) => url.origin === deviceOrigin && !url.pathname.startsWith('/.astrion/'),
    { timeout }
  );
  const view = await page.evaluate(() => sessionStorage.getItem('astrion.remote.view'));
  if (!view || !/^[A-Za-z0-9_-]{43}$/.test(view)) {
    fail(`device page did not expose a valid session view after HTTP ${status}`);
  }
  stage(`${label}: Host landing ${new URL(page.url()).pathname}, view=${view}`);
  return { status, view, url: page.url() };
}

async function gotoHostPath(page, url, hostPassword, timeout) {
  await page.goto(url, { waitUntil: 'domcontentloaded', timeout });
  if (
    (await page
      .locator('#password')
      .isVisible()
      .catch(() => false)) ||
    page.url().includes('/login')
  ) {
    await ensureHostLoggedIn(page, hostPassword, timeout);
    await page.goto(url, { waitUntil: 'domcontentloaded', timeout });
  }
  await ensureHostLoggedIn(page, hostPassword, timeout);
}

async function findVisibleToken(page, token, reply, timeout) {
  await page.waitForFunction(
    ({ token: marker, reply: replyText }) => {
      const text = document.body?.innerText || '';
      return !!marker && text.includes(marker) && (!replyText || text.includes(replyText));
    },
    { token, reply },
    { timeout }
  );
}

async function snapshot(page, token, reply, timeout) {
  await findVisibleToken(page, token, reply, timeout);
  return page.evaluate(
    async ({ marker }) => {
      const text = document.body?.innerText || '';
      const index = text.indexOf(marker);
      const state = window.history.state || {};
      const url = new URL(location.href);
      // Mobile web strips ?workspace_id after bootstrap (single-view mode),
      // so read the store's committed workspace rather than only the URL.
      let workspace = url.searchParams.get('workspace_id') || '';
      if (!workspace) {
        try {
          const app = document.querySelector('#app')?.__vue_app__;
          const pinia = app?.config?.globalProperties?.$pinia;
          const chat = pinia?._s?.get('chat');
          workspace = String(chat?.currentHostWorkspaceId || '');
        } catch {
          // Fall through to the Host API below.
        }
      }
      if (!workspace) {
        try {
          const response = await fetch('/api/host/workspaces', { credentials: 'same-origin' });
          const payload = await response.json();
          workspace = String(payload?.data?.current_workspace_id || '');
        } catch {
          // Leave it empty and let the caller report the mismatch.
        }
      }
      return {
        url: location.href,
        path: location.pathname,
        workspace,
        title: document.title,
        state_conversation_id: state.conversationId || null,
        state_workspace_id: state.workspaceId || null,
        display_token_index: index,
        display_sample:
          index >= 0 ? text.slice(Math.max(0, index - 70), index + marker.length + 140) : '',
        body_text_length: text.length
      };
    },
    { marker: token }
  );
}

function sameConversationUrl(before, after, label) {
  const a = new URL(before);
  const b = new URL(after);
  const same =
    a.origin === b.origin &&
    a.pathname === b.pathname &&
    (a.searchParams.get('workspace_id') || '') === (b.searchParams.get('workspace_id') || '');
  if (!same) {
    fail(
      `${label} URL changed after browser reopen: ${a.pathname}${a.search} -> ${b.pathname}${b.search}`
    );
  }
}

async function waitForBookmark(page, id, mode, timeout) {
  await page.waitForFunction(
    ({ expectedId, expectedMode }) => {
      const view = sessionStorage.getItem('astrion.remote.view');
      if (!view) return false;
      const raw = localStorage.getItem(`astrion.remote.last.${view}`);
      if (!raw) return false;
      try {
        const bookmark = JSON.parse(raw);
        return bookmark.mode === expectedMode && bookmark.id === expectedId;
      } catch {
        return false;
      }
    },
    { expectedId: id, expectedMode: mode },
    { timeout }
  );
  return page.evaluate(() => {
    const view = sessionStorage.getItem('astrion.remote.view');
    const raw = view ? localStorage.getItem(`astrion.remote.last.${view}`) : null;
    return raw ? JSON.parse(raw) : null;
  });
}

async function createChatConversation(page, modelKey, message) {
  if (!modelKey) fail('model_key is required to create a real Chat conversation');
  const payload = {
    operation_id: randomUUID(),
    conversation_id: null,
    presentation_id: randomUUID(),
    message,
    parent_id: null,
    model_key: modelKey,
    thinking_mode: false,
    settings: {
      reasoning_effort: null,
      chatgpt_fast_mode: false,
      network_enabled: false
    },
    images: [],
    videos: []
  };
  const result = await page.evaluate(async (body) => {
    await window.ensureCsrfToken?.();
    const response = await fetch('/api/chat/tasks', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      credentials: 'same-origin',
      body: JSON.stringify(body)
    });
    const value = await response.json().catch(() => ({}));
    if (!response.ok || value.success === false || !value.data) {
      throw new Error(`Chat task creation failed: HTTP ${response.status} ${value.error || ''}`);
    }
    return value.data;
  }, payload);
  if (!result.conversation_id) fail('Chat task creation returned no conversation_id');
  return result.conversation_id;
}

async function main() {
  const input = await loadInput();
  if (!input) fail('missing fixture JSON');

  const relayOrigin = normalizeOrigin(input.relay_origin, 'relay_origin');
  const deviceOrigin = normalizeOrigin(input.device_origin, 'device_origin');
  const hostPassword = String(input.host_password || '');
  const relayAccount = String(input.relay_account || '');
  const relayPassword = String(input.relay_password || '');
  if (!relayAccount || !relayPassword) fail('relay_account/relay_password are required');
  if (!hostPassword) fail('host_password is required');

  const conversationId = String(input.conversation_id || input.agent_conversation_id || '');
  if (!/^conv_[A-Za-z0-9_]+$/.test(conversationId)) {
    fail('conversation_id must be a real conv_* Agent conversation ID');
  }
  const agentMessage = String(input.message || input.agent_message || '');
  if (!agentMessage) fail('message is required to verify the Agent display');
  const agentReply = String(input.reply || input.agent_reply || '');
  const workspaceId = String(input.workspace_id ?? input.agent_workspace_id ?? 'default');
  const modelKey = String(input.model_key || input.chat_model_key || '');
  const deviceName = String(input.device_name || '');
  const timeout = Math.max(15_000, Number(input.timeout_seconds || 120) * 1000);
  const profileDir = String(input.profile_dir || '');
  if (!profileDir) fail('profile_dir is required so the user-data directory is preserved');
  mkdirSync(profileDir, { recursive: true });

  const chatMessage = String(
    input.chat_message ||
      'Browser reopen Chat probe: this Chat conversation must survive a full browser close.'
  );
  const chatReply = String(input.chat_reply || agentReply || '');

  const allowed = new Set([
    new URL(relayOrigin).hostname.toLowerCase(),
    new URL(deviceOrigin).hostname.toLowerCase(),
    'localhost',
    '127.0.0.1',
    '::1'
  ]);
  const external = [];
  const pageErrors = [];
  const spki = leafSpkiHash(input);
  const { chromium } = require(input.playwright_module || 'playwright');
  const executablePath = resolveExecutable(chromium, input);
  if (!executablePath) fail('no Chromium/Chrome executable found for the browser check');
  const options = launchOptions(input, spki, executablePath);

  let context = await chromium.launchPersistentContext(profileDir, options);
  let page = context.pages()[0] || (await context.newPage());
  const attach = async (ctx, pg) => {
    await installRequestGuard(ctx, allowed, external);
    pg.on('pageerror', (error) => pageErrors.push(String(error.message || error)));
  };
  await attach(context, page);

  const result = {
    ok: true,
    profile_dir: profileDir,
    relay_origin: relayOrigin,
    device_origin: deviceOrigin,
    pinned_spki_sha256: spki,
    initial_python_view: input.view || null,
    cycles: [],
    external_requests_blocked: external,
    page_errors: pageErrors
  };

  try {
    // ---- Cycle 1: Agent -------------------------------------------------
    stage('agent: relay login');
    await ensureRelayDashboard(page, relayOrigin, relayAccount, relayPassword, timeout);
    const agentClaim = await openDeviceFromRelay(
      page,
      deviceOrigin,
      deviceName,
      timeout,
      'agent-first'
    );
    const agentClaimedView = agentClaim.view;
    stage('agent: host login');
    await ensureHostLoggedIn(page, hostPassword, timeout);

    const agentSegment = conversationSegment(conversationId);
    const agentQuery = workspaceId ? `?workspace_id=${encodeURIComponent(workspaceId)}` : '';
    const agentUrl = `${deviceOrigin}/${agentSegment}${agentQuery}`;
    stage('agent: open conversation');
    await gotoHostPath(page, agentUrl, hostPassword, timeout);
    await page.waitForURL(
      (url) => url.origin === deviceOrigin && url.pathname === `/${agentSegment}`,
      { timeout }
    );
    stage('agent: snapshot before close');
    const agentBefore = await snapshot(page, agentMessage, agentReply, timeout);
    if (agentBefore.workspace !== workspaceId) {
      fail(`Agent workspace query changed to ${JSON.stringify(agentBefore.workspace)}`);
    }
    const agentBookmark = await waitForBookmark(page, conversationId, 'agent', timeout);
    result.cycles.push({
      mode: 'agent',
      conversation_id: conversationId,
      claim: {
        http_status: agentClaim.status,
        landing_path: new URL(agentClaim.url).pathname,
        view: agentClaimedView
      },
      before: agentBefore,
      bookmark: agentBookmark
    });

    // Destroy the browser process, keep the profile directory.  This is the
    // actual "phone page closed" event, not just a reload.
    stage('agent: close browser process');
    await context.close();
    context = await chromium.launchPersistentContext(profileDir, options);
    page = context.pages()[0] || (await context.newPage());
    await attach(context, page);

    // Reopen through the Relay UI again.  The persistent profile carries the
    // Relay login + device cookie, so no credentials are re-entered here.
    stage('agent: relay session after relaunch');
    await ensureRelayDashboardWithoutLogin(page, relayOrigin, timeout, 'agent-reopen');
    const agentReopenClaim = await openDeviceFromRelay(
      page,
      deviceOrigin,
      deviceName,
      timeout,
      'agent-reopen'
    );
    const agentViewSame = agentReopenClaim.view === agentClaimedView;
    if (!agentViewSame) {
      fail('Agent reopen ticket returned a different Relay view');
    }
    stage('agent: host session after relaunch');
    await assertHostSessionPreserved(page, timeout, 'agent-reopen');
    await page.waitForURL(
      (url) => url.origin === deviceOrigin && url.pathname === `/${agentSegment}`,
      { timeout }
    );
    stage('agent: snapshot after reopen');
    const agentAfter = await snapshot(page, agentMessage, agentReply, timeout);
    sameConversationUrl(agentBefore.url, agentAfter.url, 'Agent');
    if (agentAfter.workspace !== agentBefore.workspace) {
      fail('Agent workspace changed after browser reopen');
    }
    if (agentAfter.state_workspace_id && agentAfter.state_workspace_id !== workspaceId) {
      fail(`Agent history workspace changed to ${JSON.stringify(agentAfter.state_workspace_id)}`);
    }
    result.cycles[0].after = agentAfter;
    result.cycles[0].reopened_claim = {
      http_status: agentReopenClaim.status,
      landing_path: new URL(agentReopenClaim.url).pathname,
      view: agentReopenClaim.view
    };
    result.cycles[0].view_same = agentViewSame;
    result.cycles[0].restored = new URL(agentAfter.url).pathname === `/${agentSegment}`;
    result.cycles[0].same_url = true;
    result.cycles[0].same_workspace = true;
    result.cycles[0].same_title = agentBefore.title === agentAfter.title;
    result.cycles[0].same_display_token = true;

    // ---- Cycle 2: Chat --------------------------------------------------
    stage('chat: create conversation');
    let chatId = String(input.chat_conversation_id || '');
    if (!chatId) {
      chatId = await createChatConversation(page, modelKey, chatMessage);
    }
    if (!/^conv_[A-Za-z0-9_]+$/.test(chatId)) {
      fail(`Chat conversation ID is invalid: ${chatId}`);
    }
    const chatSegment = conversationSegment(chatId);
    const chatUrl = `${deviceOrigin}/chat/${chatSegment}`;
    stage('chat: open conversation');
    await gotoHostPath(page, chatUrl, hostPassword, timeout);
    await page.waitForURL(
      (url) => url.origin === deviceOrigin && url.pathname === `/chat/${chatSegment}`,
      { timeout }
    );
    stage('chat: snapshot before close');
    const chatBefore = await snapshot(page, chatMessage, chatReply, timeout);
    const chatBookmark = await waitForBookmark(page, chatId, 'chat', timeout);
    result.cycles.push({
      mode: 'chat',
      conversation_id: chatId,
      claim: null,
      before: chatBefore,
      bookmark: chatBookmark
    });

    stage('chat: close browser process');
    await context.close();
    context = await chromium.launchPersistentContext(profileDir, options);
    page = context.pages()[0] || (await context.newPage());
    await attach(context, page);

    stage('chat: relay session after relaunch');
    await ensureRelayDashboardWithoutLogin(page, relayOrigin, timeout, 'chat-reopen');
    const chatReopenClaim = await openDeviceFromRelay(
      page,
      deviceOrigin,
      deviceName,
      timeout,
      'chat-reopen'
    );
    const chatViewSame = chatReopenClaim.view === agentClaimedView;
    if (!chatViewSame) {
      fail('Chat reopen ticket returned a different Relay view');
    }
    stage('chat: host session after relaunch');
    await assertHostSessionPreserved(page, timeout, 'chat-reopen');
    await page.waitForURL(
      (url) => url.origin === deviceOrigin && url.pathname === `/chat/${chatSegment}`,
      { timeout }
    );
    stage('chat: snapshot after reopen');
    const chatAfter = await snapshot(page, chatMessage, chatReply, timeout);
    sameConversationUrl(chatBefore.url, chatAfter.url, 'Chat');
    if (chatAfter.workspace !== chatBefore.workspace) {
      fail('Chat workspace changed after browser reopen');
    }
    result.cycles[1].after = chatAfter;
    result.cycles[1].reopened_claim = {
      http_status: chatReopenClaim.status,
      landing_path: new URL(chatReopenClaim.url).pathname,
      view: chatReopenClaim.view
    };
    result.cycles[1].view_same = chatViewSame;
    result.cycles[1].restored = new URL(chatAfter.url).pathname === `/chat/${chatSegment}`;
    result.cycles[1].same_url = true;
    result.cycles[1].same_workspace = true;
    result.cycles[1].same_title = chatBefore.title === chatAfter.title;
    result.cycles[1].same_display_token = true;

    result.ok = true;
    return result;
  } finally {
    await context.close().catch(() => {});
  }
}

const started = Date.now();
main()
  .then((result) => {
    result.elapsed_seconds = Math.round((Date.now() - started) / 100) / 10;
    console.log(JSON.stringify(result, null, 2));
  })
  .catch((error) => {
    console.error(`BROWSER CHECK FAILED: ${error?.message || error}`);
    if (error?.stack) console.error(error.stack);
    process.exitCode = 1;
  });
