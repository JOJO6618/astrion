const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const { DatabaseSync } = require('node:sqlite');
const { expect } = require('playwright/test');
const cards = require('./ui_cards.cjs');

function prepare(project, data, repository) {
  fs.copyFileSync(path.join(repository, 'static/src/components/asta/assets/apricot.png'), path.join(project, 'fixture.png'));
  fs.writeFileSync(path.join(project, 'fixture.txt'), 'Independent attachment fixture\n');
  const video = spawnSync('ffmpeg', ['-hide_banner', '-loglevel', 'error', '-f', 'lavfi', '-i', 'color=c=blue:s=160x90:r=24', '-t', '1', '-c:v', 'libvpx', '-an', path.join(project, 'fixture.webm')], { encoding: 'utf8' });
  assert.equal(video.status, 0, video.stderr);
  const db = new DatabaseSync(path.join(data, 'asta/messages.sqlite3'));
  db.exec('CREATE TABLE messages(seq INTEGER PRIMARY KEY AUTOINCREMENT,id TEXT UNIQUE NOT NULL,created_at REAL NOT NULL,body TEXT NOT NULL,revision INTEGER NOT NULL DEFAULT 0); CREATE TABLE clock(id INTEGER PRIMARY KEY CHECK(id=1),revision INTEGER NOT NULL); INSERT INTO clock VALUES(1,240);');
  const insert = db.prepare('INSERT INTO messages(id,created_at,body,revision) VALUES(?,?,?,?)');
  for (let i = 0; i < 240; i++) {
    const id = `history-${i}`, created = Date.now() / 1000 - (240 - i) * 60;
    insert.run(id, created, JSON.stringify({ id, created_at: created, role: i % 2 ? 'user' : 'assistant', type: 'text', status: 'sent', text: `Historical fixture ${i}: ${'A deliberately wrapped history paragraph. '.repeat(5)}` }), i + 1);
  }
  db.close();
}

async function configure(context, origin, modelKey = 'asta-ui-model') {
  const token = (await (await context.request.get(`${origin}/api/csrf-token`)).json()).token;
  const headers = { 'X-CSRF-Token': token, 'X-Astrion-Workspace-Id': 'asta-ui-fixture' };
  const conversationResponse = await context.request.post(`${origin}/api/conversations`, { headers, data: { settings: { work_mode: 'execute', permission_mode: 'unrestricted', execution_mode: 'sandbox', network_permission: 'restricted', run_mode: 'fast', thinking_mode: false, reasoning_effort: null, model_key: modelKey } } });
  const conversation = await conversationResponse.json();
  assert.equal(conversationResponse.status(), 201, JSON.stringify(conversation));
  const conversationId = conversation.conversation_id || conversation.data?.conversation_id;
  assert.ok(conversationId, JSON.stringify(conversation));
  const planResponse = await context.request.post(`${origin}/api/schedules`, { headers, data: { workspace_id: 'asta-ui-fixture', definition: { schema_version: 1, name: 'Fixture future plan', message: 'Fixture only, never due during this test', enabled: false, target: { workspace_id: 'asta-ui-fixture' }, schedule: { type: 'once', timezone: 'UTC', date: '2095-04-02', times: ['10:00'] }, goal: { mode: 'off' } } } });
  const plan = await planResponse.json(); assert.equal(planResponse.status(), 200, JSON.stringify(plan));
  return { conversationId, scheduleId: plan.data.definition.id, calls: [
    { intent: '展示附件和入口', type: 'text', text: 'Extras fixture' },
    { intent: '发送图片', type: 'image', attachments: [{ path: 'fixture.png' }] },
    { intent: '发送视频', type: 'video', attachments: [{ path: 'fixture.webm' }] },
    { intent: '发送文件', type: 'file', attachments: [{ path: 'fixture.txt' }] },
    { intent: '提供设置入口', type: 'card', card: { type: 'settings', section: 'personalization' } },
    { intent: '提供对话入口', type: 'card', card: { type: 'conversation', workspace_id: 'asta-ui-fixture', conversation_id: conversationId } },
    { intent: '提供计划', type: 'card', card: { type: 'schedule', schedule_id: plan.data.definition.id } }
  ] };
}

async function exercise({ page, context, origin, root, project, snapshot, history, extra }) {
  const composer = page.getByRole('textbox', { name: '给 Asta 发消息', exact: true });
  await page.setViewportSize({ width: 1280, height: 900 });
  assert.ok(await page.locator('.asta-shell').evaluate(el => Math.abs(el.getBoundingClientRect().height - innerHeight) < 2), 'Asta must stay within the viewport with long history');
  await composer.fill('');
  await page.locator('.asta-compose input[type=file]').setInputFiles([path.join(project, 'fixture.png'), path.join(project, 'fixture.webm')]);
  await expect(page.locator('.asta-compose-attachments .asta-attachment')).toHaveCount(2);
  await page.locator('.asta-thumbnail').first().click();
  const lightbox = page.getByRole('dialog', { name: '图片预览', exact: true });
  await expect(lightbox).toBeVisible(); await expect.poll(() => lightbox.locator('img').evaluate(el => el.naturalWidth)).toBeGreaterThan(0);
  await page.keyboard.press('Escape'); await expect(lightbox).toBeHidden();
  await page.getByRole('button', { name: '添加附件', exact: true }).click();
  await page.getByRole('option', { name: '选择电脑文件', exact: true }).click();
  const picker = page.getByRole('dialog', { name: '选择 Host 文件', exact: true });
  await picker.getByRole('button', { name: 'fixture.txt', exact: true }).click();
  await picker.getByRole('button', { name: '添加 1 个文件', exact: true }).click(); await expect(picker).toBeHidden();
  console.log('Asta upload/lightbox/Host file picker passed');
  await page.reload(); await expect(page.locator('.asta-name')).toHaveText('Renamed fixture');
  await expect(page.locator('.asta-compose-attachments .asta-attachment')).toHaveCount(2);
  await expect(page.locator('.asta-compose-attachments .file-chip')).toHaveCount(1);
  await composer.fill('media fixture'); await page.getByRole('button', { name: '发送', exact: true }).click();
  await expect.poll(async () => (await history()).messages.find(row => row.role === 'user' && row.text === 'media fixture')?.images?.length).toBe(1);
  const sent = (await history()).messages.find(row => row.role === 'user' && row.text === 'media fixture');
  assert.equal(sent.videos.length, 1); assert.equal(sent.files.length, 1);
  await expect(page.locator('.asta-compose-attachments')).toHaveCount(0);
  await expect.poll(async () => (await snapshot()).running).toBe(false);
  await composer.fill('show extras'); await page.getByRole('button', { name: '发送', exact: true }).click();
  await expect.poll(async () => (await history()).messages.some(row => row.card?.type === 'schedule')).toBe(true);
  await expect.poll(async () => (await snapshot()).running).toBe(false);
  await page.waitForResponse(response => response.url().includes('/api/asta/changes?'));
  await cards.checkExtras(page, root);
  // All outgoing messages have gone through the production model tool loop.
  const rows = (await history()).messages;
  await page.locator('.asta-scroll').hover(); await page.mouse.wheel(0, -100);
  await expect(page.locator('.asta-shell')).toHaveAttribute('data-follow-state', 'escaped');
  async function reveal(id) {
    const selector = '[data-message-id="' + id + '"]';
    await page.locator('.asta-scroll').evaluate(el => { el.scrollTop = el.scrollHeight; });
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    for (let i = 0; i < 40; i++) {
      if (await page.locator(selector).count()) return page.locator(selector);
      await page.locator('.asta-scroll').evaluate(el => { el.scrollTop = Math.max(0, el.scrollTop - 300); });
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    }
    throw new Error('Virtual row not found: ' + id);
  }
  console.log('Asta user media send and assistant attachments/cards persisted');
  const image = rows.find(row => row.role === 'assistant' && row.type === 'image'); assert.ok(image);
  await reveal(image.id);
  await page.locator(`[data-message-id="${image.id}"] .asta-message-image`).click();
  await expect(lightbox).toBeVisible(); await expect(lightbox.locator('img')).toHaveJSProperty('complete', true);
  await page.keyboard.press('Escape'); await expect(lightbox).toBeHidden();
  const videoRow = rows.find(row => row.role === 'assistant' && row.type === 'video');
  await reveal(videoRow.id);
  const video = page.locator(`[data-message-id="${videoRow.id}"] video`);
  await video.scrollIntoViewIfNeeded(); await expect.poll(() => video.evaluate(el => el.readyState)).toBeGreaterThanOrEqual(2);
  await video.evaluate(el => el.play()); await expect.poll(() => video.evaluate(el => el.currentTime)).toBeGreaterThan(0);
  await video.evaluate(el => el.pause());
  const file = rows.find(row => row.role === 'assistant' && row.type === 'file');
  await reveal(file.id);
  await expect(page.locator(`[data-message-id="${file.id}"] .file-chip`)).toHaveText(/fixture.txt/);
  await page.locator('.asta-scroll').evaluate(el => { el.scrollTop = el.scrollHeight; });
  const enable = page.getByRole('button', { name: '开启', exact: true }); await enable.click();
  await expect(page.getByRole('button', { name: /^已开启/, exact: false })).toBeDisabled();
  assert.equal((await (await context.request.get(`${origin}/api/schedules/${extra.scheduleId}`)).json()).data.definition.enabled, true);
  await page.getByRole('button', { name: '打开设置', exact: true }).click();
  await expect(page).toHaveURL(`${origin}/settings/personalization`);
  await expect(page.getByRole('heading', { name: '个性化', exact: true })).toBeVisible();
  await page.goto(`${origin}/asta`); await page.getByRole('button', { name: '打开对话', exact: true }).click();
  await expect(page).toHaveURL(`${origin}/${extra.conversationId}?workspace_id=asta-ui-fixture`);
  await expect(page.locator('.input-area')).toBeVisible();
  await page.goto(`${origin}/asta`); await expect(page.locator('.asta-name')).toHaveText('Renamed fixture');
  // Actual HTTP pagination and real virtua DOM, seeded with synthetic historical rows.
  const beforeRequests = [];
  page.on('response', response => { if (/\/api\/asta\/messages\?limit=24&before=/.test(response.url())) beforeRequests.push(response.url()); });
  const scroller = page.locator('.asta-scroll');
  await scroller.hover(); await page.mouse.wheel(0, -240);
  await expect(page.locator('.asta-shell')).toHaveAttribute('data-follow-state', 'escaped');
  await scroller.evaluate(el => { el.scrollTop = 180; });
  await expect(page.locator('.asta-message-row').first()).toBeAttached();
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  await expect.poll(() => page.locator('.asta-message-row').count()).toBeLessThan(40);
  const anchor = await page.locator('.asta-message-row').evaluateAll(els => {
    const e = els.find(el => el.getBoundingClientRect().top > 150) || els[0]; return { id: e.dataset.messageId, top: e.getBoundingClientRect().top };
  });
  await scroller.evaluate(el => { el.scrollTop = 0; });
  await expect.poll(() => beforeRequests.length).toBeGreaterThan(0);
  await expect.poll(() => scroller.evaluate(el => el.scrollTop)).toBeGreaterThan(0);
  const scrollEvidence = await page.evaluate(() => ({ top: document.querySelector('.asta-scroll').scrollTop, mounted: document.querySelectorAll('.asta-message-row').length, canvasWidth: document.querySelector('.asta-header-edge').width }));
  assert.ok(scrollEvidence.canvasWidth > 0); assert.ok(scrollEvidence.top > 0, 'Prepend must preserve the existing viewport instead of jumping to zero');
  fs.writeFileSync(path.join(root, 'extras.json'), JSON.stringify({ sent, extra, beforeRequests, anchor, scrollEvidence }, null, 2));
  await page.screenshot({ path: path.join(root, 'asta-history.png'), fullPage: true });
  const identity = (await snapshot()).conversation_id;
  await composer.fill('wait fixture'); await page.getByRole('button', { name: '发送', exact: true }).click();
  await expect.poll(async () => (await snapshot()).running).toBe(true);
  await expect(page.getByRole('button', { name: '停止', exact: true })).toHaveCount(0);
  await expect.poll(async () => (await history()).messages.some(row => row.role === 'user' && row.text === 'wait fixture')).toBe(true);
  await expect(composer).toBeEnabled();
  await composer.fill('Guidance remains available while running');
  await expect(page.getByRole('button', { name: '发送', exact: true })).toBeEnabled();
  const count = (await history()).messages.length;
  await page.getByRole('button', { name: '更多操作', exact: true }).click();
  const disable = page.getByRole('option', { name: '关闭 Asta', exact: true });
  await page.waitForResponse(response => response.url().includes('/api/asta/changes?'));
  await page.waitForResponse(response => response.url().includes('/api/asta/changes?'));
  await expect(disable).toBeVisible(); await disable.click();
  await expect.poll(async () => (await snapshot()).running).toBe(false);
  assert.equal((await snapshot()).settings.enabled, false);
  await page.getByRole('button', { name: '启用 Asta', exact: true }).click();
  await expect(composer).toBeVisible();
  assert.equal((await snapshot()).conversation_id, identity);
  assert.equal((await history()).messages.length, count);
  assert.equal((await snapshot()).welcomed, true);
  console.log('Asta has no stop entry; disable cancels main and reopen preserves conversation');
}
module.exports = { prepare, configure, exercise };
