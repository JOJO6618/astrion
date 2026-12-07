// Exercise the Custom Tab the delivered APK has already opened in its temporary AVD.
import { readFileSync } from 'node:fs';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright';

const input = JSON.parse(readFileSync(0, 'utf8'));
const trace = [];
let stage = 'attach';
let browser;
let page;
const result = { phase: input.phase };

function address(raw) {
  const url = new URL(raw);
  return url.origin + url.pathname;
}

function logStage(name) {
  stage = name;
  process.stderr.write(`[android-web] ${input.phase} ${name}\n`);
}

function record(event) {
  trace.push(event);
  if (trace.length > 55) trace.shift();
}

async function relayTab() {
  const deadline = Date.now() + 20000;
  do {
    const visible = [];
    for (const context of browser.contexts()) {
      for (const candidate of context.pages()) {
        if (address(candidate.url()) !== input.relay_origin + '/') continue;
        if (await candidate.evaluate(() => document.visibilityState === 'visible').catch(() => false)) {
          visible.push(candidate);
        }
      }
    }
    if (visible.length === 1) return visible[0];
    if (visible.length > 1) throw new Error('Multiple foreground Relay pages');
    await delay(150);
  } while (Date.now() < deadline);
  throw new Error('The foreground Android Relay Custom Tab did not appear');
}

async function visibleConversationRow() {
  const history = page.locator('.mobile-panel-fab:not(.mobile-topbar-quickdock)');
  await history.click();
  const drawer = page.locator('.mobile-panel-sheet--conversation');
  await drawer.waitFor({ state: 'visible' });
  const rows = drawer.locator('.conversation-item:visible');
  await rows.first().waitFor({ state: 'visible' });
  // A completed row can show a check in place of its actions button. This
  // isolated workspace contains a single conversation when that happens.
  const identified = rows.filter({ has: page.locator(`[data-action-trigger="${input.conversation_id}"]`) });
  if (await identified.count() === 1) return identified.locator('.conversation-title');
  if (await rows.count() === 1) return rows.locator('.conversation-title');
  throw new Error('Could not identify a unique conversation in the history drawer');
}

async function visibleExchange(message, replyText) {
  await page.locator('.user-message').getByText(message, { exact: true }).waitFor({ state: 'visible' });
  const reply = page.locator('.assistant-message').getByText(replyText, { exact: true });
  await reply.waitFor({ state: 'visible' });
  await reply.scrollIntoViewIfNeeded();
  const deadline = Date.now() + 10000;
  let sample;
  do {
    sample = await reply.evaluate(element => {
      const rect = element.getBoundingClientRect();
      const left = Math.max(0, rect.left), right = Math.min(innerWidth, rect.right);
      const top = Math.max(0, rect.top), bottom = Math.min(innerHeight, rect.bottom);
      const hit = left < right && top < bottom
        ? document.elementFromPoint((left + right) / 2, (top + bottom) / 2) : null;
      return {
        foreground: document.visibilityState === 'visible',
        exposed: Boolean(hit && (element.contains(hit) || hit.contains(element))),
        top_element: hit?.tagName, top_class: hit?.getAttribute('class')?.slice(0, 100),
        text: element.innerText.trim()
      };
    });
    if (sample.foreground && sample.exposed && sample.text === replyText) return sample.text;
    await delay(150);
  } while (Date.now() < deadline);
  throw new Error(`Assistant reply not visible after 10s (foreground=${sample.foreground}, top=${sample.top_element}.${sample.top_class})`);
}

async function verifySnapshot(response) {
  if (!response || response.status() !== 200) throw new Error('This tab did not receive the target snapshot');
  const { success, data } = await response.json();
  if (!success || data?.conversation_id !== input.conversation_id || data.workspace_id !== input.workspace_id) {
    throw new Error('Snapshot conversation or workspace differs');
  }
  const expected = [['user', input.message], ['assistant', input.reply]];
  if (input.phase === 'reopen' && input.followup_message) {
    expected.push(['user', input.followup_message], ['assistant', input.followup_reply]);
  }
  const history = data.messages;
  if (!Array.isArray(history)) throw new Error('No committed message history in snapshot');
  let previous = -1;
  const indices = [];
  for (const [role, text] of expected) {
    const index = history.findIndex((item, i) => i > previous && item.role === role && item.content === text);
    if (index < 0) throw new Error(`Missing exact ${role} text in the committed snapshot`);
    previous = index;
    indices.push(index);
  }
  result.snapshot = { conversation_id: data.conversation_id, workspace_id: data.workspace_id, message_indices: indices };
}

async function submitFromPhone() {
  logStage('Send from Android composer');
  await page.locator('.stadium-input-editor[contenteditable="true"]').fill(input.followup_message);
  const [accepted] = await Promise.all([
    page.waitForResponse(r => address(r.url()) === input.device_origin + '/api/tasks' && r.request().method() === 'POST'),
    page.locator('button.send-btn').click()
  ]);
  if (accepted.status() !== 202) throw new Error(`Task submission returned HTTP ${accepted.status()}`);
  const sent = accepted.request().postDataJSON();
  const { success, data: receipt } = await accepted.json();
  if (sent?.message !== input.followup_message || sent.conversation_id !== input.conversation_id ||
      !success || receipt?.conversation_id !== input.conversation_id || !receipt.task_id) {
    throw new Error('Android submission and receipt do not identify the expected turn');
  }
  result.submitted_task = receipt.task_id;
}

async function checkPage() {
  browser = await chromium.connectOverCDP(`http://127.0.0.1:${input.port}`, {
    noDefaults: true, timeout: 20000
  });
  page = await relayTab();
  const session = await page.context().newCDPSession(page);
  const { targetInfo } = await session.send('Target.getTargetInfo');
  result.tab_id = targetInfo.targetId;
  if (!result.tab_id || input.existing_tabs?.includes(result.tab_id)) {
    throw new Error('Connect did not open a fresh tab');
  }
  await session.send('Network.enable');
  await session.send('Network.setCacheDisabled', { cacheDisabled: true });
  page.setDefaultTimeout(45000);
  page.setDefaultNavigationTimeout(55000);
  result.user_agent = await page.evaluate(() => navigator.userAgent);
  if (!/Android.*Chrome\//.test(result.user_agent)) throw new Error('Expected Android Chrome');
  page.on('pageerror', error => record({ script_error: error.name, message: error.message.slice(0, 200) }));
  page.on('crash', () => record({ renderer: 'crashed' }));
  page.on('requestfailed', request => record({ path: address(request.url()), failure: request.failure()?.errorText }));
  const bootstrapPath = `/api/conversations/${input.conversation_id}/bootstrap`;
  let snapshotResponse;
  result.tab_route = [];
  page.on('response', response => {
    const url = new URL(response.url());
    const method = response.request().method();
    if (url.origin === input.device_origin && url.pathname === bootstrapPath && method === 'GET') {
      result.tab_bootstrap_status = response.status();
      snapshotResponse = response;
    }
    if ([input.relay_origin, input.device_origin].includes(url.origin) &&
        /\/(?:password|claim|open|host-login|bootstrap)$/.test(url.pathname)) {
      result.tab_route.push({ host: url.host, method, path: url.pathname, status: response.status() });
    }
    if (response.status() >= 400 || /(?:claim|open|host-login|bootstrap|\/new|\/login)$/.test(url.pathname)) {
      record({ path: address(response.url()), method: response.request().method(), status: response.status() });
    }
  });

  logStage('Relay account');
  await page.locator('#auth-form:visible, #dashboard:visible').first().waitFor();
  result.relay_login = await page.locator('#auth-form').isVisible();
  if (result.relay_login) {
    await page.locator('#name').fill(input.relay_account);
    await page.locator('#password').fill(input.relay_password);
    await page.locator('#password-action').click();
  }
  logStage('Open paired device');
  const row = page.locator('#devices li').filter({ hasText: input.device_name });
  await row.getByRole('button', { name: '打开 Astrion', exact: true }).click();
  await page.waitForURL(url => url.origin === input.device_origin && !url.pathname.startsWith('/.astrion/'));

  logStage('Host login');
  await page.locator('#password:visible, .main-container:visible').first().waitFor();
  result.host_login = await page.locator('#password').isVisible();
  if (result.host_login) {
    await page.locator('#password').fill(input.host_password);
    await page.locator('form button[type="submit"]').click();
  }
  await page.locator('.main-container').waitFor({ state: 'visible' });
  if (input.phase === 'initial') {
    logStage('Host conversation history');
    const title = await visibleConversationRow();
    result.selected_title = await title.innerText();
    await title.click();
  }
  logStage('Original conversation and assistant reply');
  const path = '/' + input.conversation_id.replace(/^conv_/, '');
  await page.waitForURL(url => url.origin === input.device_origin && url.pathname === path);
  result.reply = await visibleExchange(input.message, input.reply);
  await verifySnapshot(snapshotResponse);
  result.visible = true;
  if (input.followup_message) {
    if (input.phase === 'initial') await submitFromPhone();
    else result.followup_reply = await visibleExchange(input.followup_message, input.followup_reply);
  }
  result.path = new URL(page.url()).pathname;
  result.selection = input.phase === 'initial' ? 'history' : 'automatic';
  if (input.phase === 'initial') {
    logStage('Close original Custom Tab');
    await page.close();
    if (!page.isClosed()) throw new Error('Original Custom Tab is still open');
    result.tab_closed = true;
  }
}

try {
  await checkPage();
  result.ok = true;
} catch (error) {
  result.ok = false;
  result.stage = stage;
  result.error_type = error.name;
  result.error = String(error.message).split('\n', 1)[0].slice(0, 350);
  result.requests = trace;
  if (page && !page.isClosed()) {
    result.location = address(page.url());
    result.title = await page.title().catch(() => null);
    result.dom = await page.evaluate(() => ({
      complete: document.readyState,
      app_children: document.querySelector('#app')?.childElementCount,
      role_messages: document.querySelectorAll('.assistant-message').length,
      history_rows: document.querySelectorAll('.conversation-item').length,
      chrome_error: document.querySelector('#error-code, .error-code')?.textContent?.trim()
    })).catch(() => null);
  }
  process.exitCode = 1;
} finally {
  if (browser) await browser.close();
  console.log(JSON.stringify(result));
}
