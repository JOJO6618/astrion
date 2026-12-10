const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { expect } = require('playwright/test');
const pause = ms => new Promise(resolve => setTimeout(resolve, ms));

async function geometry(page) {
  return page.evaluate(() => {
    const shell = document.querySelector('.asta-compose-shell');
    const input = shell.querySelector('textarea'), attach = shell.querySelector('.asta-attach'), send = shell.querySelector('.asta-send');
    const scroll = document.querySelector('.asta-scroll');
    const css = getComputedStyle(shell), text = getComputedStyle(input), button = getComputedStyle(send);
    const rect = el => { const r = el.getBoundingClientRect(); return { top: r.top, bottom: r.bottom, left: r.left, width: r.width, height: r.height }; };
    return { shell: rect(shell), input: rect(input), attach: rect(attach), send: rect(send), scroll: rect(scroll),
      radius: css.borderRadius, padding: css.padding, border: css.borderColor, background: css.backgroundColor,
      font: text.fontFamily, size: text.fontSize, line: text.lineHeight, wrapperFont: getComputedStyle(shell.parentElement).fontFamily,
      buttonRadius: button.borderRadius, buttonBackground: button.backgroundColor,
      mask: getComputedStyle(scroll).maskImage, footerBefore: getComputedStyle(document.querySelector('.asta-footer'), '::before').content,
      remain: scroll.scrollHeight - scroll.clientHeight - scroll.scrollTop,
      state: document.querySelector('.asta-shell').dataset.followState,
      conversationSurface: getComputedStyle(document.querySelector('.asta-shell')).backgroundColor };
  });
}
async function checkTheme(page, theme, root) {
  const editor = page.locator('.asta-compose textarea');
  await editor.fill('123');
  // Wait for the shared stadium shell's 450ms initial border transition.
  await page.waitForTimeout(500);
  await expect(page.locator('.asta-compose')).not.toHaveClass(/is-multiline/);
  const compact = await geometry(page);
  assert.equal(compact.radius, '18px'); assert.equal(compact.padding, '10px');
  assert.equal(compact.send.width, 32); assert.equal(compact.send.height, 32); assert.equal(compact.buttonRadius, '8px');
  assert.equal(compact.size, '15px'); assert.equal(compact.line, '23px'); assert.match(compact.font, /Iowan/); assert.match(compact.wrapperFont, /sans-serif/);
  assert.ok(Math.abs((compact.input.top + compact.input.height / 2) - (compact.send.top + 16)) < 1);
  assert.ok(Math.abs(compact.scroll.bottom - compact.shell.bottom) < 1, 'Viewport must end below the input, not above it');
  assert.equal(compact.mask, 'none'); assert.equal(compact.footerBefore, 'none');
  if (theme === 'light') assert.equal(compact.background, compact.conversationSurface);
  await editor.blur(); const blurred = await geometry(page); assert.equal(blurred.border, compact.border);
  await page.locator('.asta-compose').screenshot({ path: path.join(root, `composer-${theme}-single.png`) });
  await editor.fill('123\n321');
  await expect(page.locator('.asta-compose')).toHaveClass(/is-multiline/);
  const multi = await geometry(page); assert.ok(multi.input.bottom < multi.attach.top); assert.equal(multi.border, compact.border);
  await page.locator('.asta-compose').screenshot({ path: path.join(root, `composer-${theme}-multi.png`) });
  await editor.fill('123\n'); await expect(page.locator('.asta-compose')).toHaveClass(/is-multiline/);
  await editor.fill('123'); await expect(page.locator('.asta-compose')).not.toHaveClass(/is-multiline/);
  return { theme, compact, multi };
}
async function exercise({ page, root, snapshot, history }) {
  const editor = page.locator('.asta-compose textarea'); const scroller = page.locator('.asta-scroll');
  await expect.poll(async () => (await geometry(page)).remain).toBeLessThan(2);
  const evidence = [];
  // Stream through the real send tool in several polling intervals.
  await editor.fill('stream fixture'); await page.getByRole('button', { name: '发送', exact: true }).click();
  await expect.poll(async () => (await history()).messages.some(row => row.status === 'streaming' && row.text?.length > 300)).toBe(true);
  for (let i = 0; i < 5; i++) {
    await pause(300); await expect.poll(async () => (await geometry(page)).remain).toBeLessThan(2);
    const value = await geometry(page); assert.equal(value.state, 'locked'); evidence.push(value);
  }
  await expect.poll(async () => (await snapshot()).running).toBe(false);
  assert.equal((await snapshot()).error, null);
  // Composer growth must preserve the final message's visible distance.
  await editor.fill('line\n'.repeat(6));
  await expect(page.locator('.asta-compose')).toHaveClass(/is-multiline/);
  await expect.poll(async () => (await geometry(page)).remain).toBeLessThan(2);
  const messageGap = () => page.evaluate(() => document.querySelector('.asta-compose-shell').getBoundingClientRect().top - [...document.querySelectorAll('.asta-message-row')].at(-1).getBoundingClientRect().bottom);
  // The footer ResizeObserver commits its spacer after the draft's Vue update.
  await expect.poll(messageGap).toBeGreaterThanOrEqual(8);
  const gap = await messageGap(); assert.ok(gap <= 30, `Latest message gap=${gap}`);
  await editor.fill('');
  // A real upward wheel escapes. New replies and a growing composer leave it alone.
  await scroller.hover(); await page.mouse.wheel(0, -420);
  await expect(page.locator('.asta-shell')).toHaveAttribute('data-follow-state', 'escaped');
  await pause(300);
  const top = await scroller.evaluate(el => el.scrollTop);
  await editor.fill('read history fixture'); await page.getByRole('button', { name: '发送', exact: true }).click();
  await expect.poll(async () => (await snapshot()).running).toBe(false);
  await page.waitForResponse(response => response.url().includes('/api/asta/changes?'));
  await editor.fill('reading\n'.repeat(6)); await pause(200);
  assert.ok(Math.abs((await scroller.evaluate(el => el.scrollTop)) - top) < 3, 'History reader must not be dragged down by content or composer growth');
  assert.equal((await geometry(page)).state, 'escaped');
  await editor.fill('');
  // User scrolls down to relock, then a new reply follows again.
  await scroller.hover(); await page.mouse.wheel(0, 100000);
  await expect(page.locator('.asta-shell')).toHaveAttribute('data-follow-state', 'locked');
  await editor.fill('relocked fixture'); await page.getByRole('button', { name: '发送', exact: true }).click();
  await expect.poll(async () => (await snapshot()).running).toBe(false);
  await expect.poll(async () => (await geometry(page)).remain).toBeLessThan(2);
  await expect(page.getByRole('button', { name: '停止', exact: true })).toHaveCount(0);
  fs.writeFileSync(path.join(root, 'layout-follow.json'), JSON.stringify({ evidence, gap, final: await geometry(page) }, null, 2));
  console.log('Composer metrics, streaming follow, history escape and relock passed');
}
module.exports = { checkTheme, exercise };
