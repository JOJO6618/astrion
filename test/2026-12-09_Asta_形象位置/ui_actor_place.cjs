// Real Asta page: the actor docks 50% larger above the composer's right end with room,
// returns to the top otherwise, and slides between the two. Called from
// test/2026-12-09_Asta/ui_page.cjs with the Host and fixture history already running.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { expect } = require('playwright/test');

const geometry = page => page.evaluate(() => {
  const box = el => { const r = el.getBoundingClientRect(); return { left: r.left, top: r.top, right: r.right, bottom: r.bottom, width: r.width, height: r.height }; };
  const shell = document.querySelector('.asta-shell');
  const canvas = document.querySelector('.asta-person .asta-actor');
  const scroller = document.querySelector('.asta-scroll');
  const rows = [...document.querySelectorAll('.asta-message-row')];
  return {
    place: shell.dataset.actorPlace, follow: shell.dataset.followState,
    person: box(document.querySelector('.asta-person')), actor: box(canvas),
    actorLayout: [canvas.clientWidth, canvas.clientHeight], buffer: [canvas.width, canvas.height], dpr: devicePixelRatio,
    composer: box(document.querySelector('.asta-compose-shell')),
    lastRow: rows.length ? box(rows.at(-1)) : null,
    remain: scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight,
    nameShown: getComputedStyle(document.querySelector('.asta-name')).display !== 'none'
  };
});

// Sample the actor every frame while it moves.
const sampleSlide = page => page.evaluate(async () => {
  const person = document.querySelector('.asta-person');
  const frames = [];
  const started = performance.now();
  await new Promise(resolve => {
    const tick = () => {
      const r = person.getBoundingClientRect();
      frames.push({ t: Math.round(performance.now() - started), left: r.left, top: r.top, width: r.width });
      if (performance.now() - started < 900) requestAnimationFrame(tick); else resolve();
    };
    requestAnimationFrame(tick);
  });
  return frames;
});

function assertDocked(g, label) {
  assert.equal(g.place, 'dock', label);
  assert.deepEqual(g.actorLayout.map(Math.round), [234, 150], `${label}: docked actor is 50% larger`);
  assert.deepEqual(g.buffer, [Math.round(234 * Math.min(g.dpr, 2)), Math.round(g.actorLayout[1] * Math.min(g.dpr, 2))], `${label}: buffer sized from layout`);
  // The docked person is nudged 32px past the composer's right edge; the drawn body stays inside.
  assert.ok(Math.abs((g.person.right - g.composer.right) - 32) <= 1, `${label}: right edge ${g.person.right} vs composer ${g.composer.right}`);
  assert.ok(g.person.bottom <= g.composer.top + 1 && g.person.bottom >= g.composer.top - 6, `${label}: stands on the composer (${g.person.bottom} vs ${g.composer.top})`);
  assert.equal(g.nameShown, false, `${label}: name hidden`);
}
function assertTop(g, label) {
  assert.equal(g.place, 'top', label);
  assert.deepEqual(g.actorLayout.map(Math.round), [156, 100], `${label}: top actor keeps its size`);
  assert.ok(g.person.top < 60, `${label}: actor at the top (${g.person.top})`);
  assert.equal(g.nameShown, false, `${label}: name hidden`);
}
function assertPinnedAbove(g, label) {
  assert.equal(g.follow, 'locked', `${label}: still following the bottom`);
  assert.ok(g.remain < 2, `${label}: at the bottom (remain ${g.remain})`);
  assert.ok(g.lastRow && g.lastRow.bottom <= g.person.top + 1, `${label}: newest row ${g.lastRow?.bottom} above actor ${g.person.top}`);
}
function assertSlid(frames, label) {
  const tops = [...new Set(frames.map(f => Math.round(f.top)))];
  const widths = [...new Set(frames.map(f => Math.round(f.width)))];
  assert.ok(tops.length >= 6, `${label}: slid through ${tops.length} positions ${JSON.stringify(frames.slice(0, 12))}`);
  assert.ok(widths.length >= 4, `${label}: scaled through ${widths.length} sizes`);
}
const settle = page => page.waitForTimeout(800);

async function exercise({ page, root, composer }) {
  const evidence = {};
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.reload();
  await expect(page.locator('.asta-person .asta-actor')).toBeVisible();
  await expect(page.locator('.asta-message-row').first()).toBeVisible();
  await settle(page);
  // Mounting places the actor directly; nothing slides on load.
  evidence.loaded = await geometry(page);
  assertDocked(evidence.loaded, 'loaded');
  assertPinnedAbove(evidence.loaded, 'loaded');
  assert.equal(await page.locator('.asta-person').evaluate(el => el.style.transform), '', 'no slide on load');
  await page.screenshot({ path: path.join(root, 'actor-dock.png') });

  // The actor rides the composer's top edge as it grows, the newest row stays above it.
  await composer.fill('line one\nline two\nline three\nline four');
  await settle(page);
  evidence.multiline = await geometry(page);
  assertDocked(evidence.multiline, 'multiline');
  assert.ok(evidence.multiline.person.bottom < evidence.loaded.person.bottom - 40, 'moved up with the composer');
  assertPinnedAbove(evidence.multiline, 'multiline');
  await page.screenshot({ path: path.join(root, 'actor-dock-multiline.png') });
  await composer.fill('');
  await settle(page);

  // Short window: slide back to the top at the old size.
  const toTop = sampleSlide(page);
  await page.setViewportSize({ width: 1280, height: 600 });
  evidence.toTop = await toTop;
  assertSlid(evidence.toTop, 'dock → top');
  evidence.top = await geometry(page);
  assertTop(evidence.top, 'short window');
  await page.screenshot({ path: path.join(root, 'actor-top-short.png') });

  const toDock = sampleSlide(page);
  await page.setViewportSize({ width: 1280, height: 900 });
  evidence.toDock = await toDock;
  assertSlid(evidence.toDock, 'top → dock');
  evidence.redocked = await geometry(page);
  assertDocked(evidence.redocked, 'redocked');
  assertPinnedAbove(evidence.redocked, 'redocked');

  // Narrow window also returns to the top.
  await page.setViewportSize({ width: 660, height: 900 });
  await settle(page);
  evidence.narrow = await geometry(page);
  assertTop(evidence.narrow, 'narrow window');
  await page.setViewportSize({ width: 1280, height: 900 });
  await settle(page);

  // A reader's line stays put while the top space folds and unfolds.
  const scroller = page.locator('.asta-scroll');
  const area = await scroller.boundingBox();
  await page.mouse.move(area.x + area.width / 2, area.y + area.height / 2);
  for (let i = 0; i < 6; i++) { await page.mouse.wheel(0, -500); await page.waitForTimeout(60); }
  await page.waitForTimeout(700);
  await expect(page.locator('.asta-shell')).toHaveAttribute('data-follow-state', 'escaped');
  const anchor = () => page.evaluate(() => {
    const middle = innerHeight / 2;
    const row = [...document.querySelectorAll('.asta-message-row')].find(el => { const r = el.getBoundingClientRect(); return r.top <= middle && r.bottom >= middle; });
    row.dataset.placeAnchor = '1';
    return row.getBoundingClientRect().top;
  });
  const anchorTop = () => page.evaluate(() => document.querySelector('[data-place-anchor]')?.getBoundingClientRect().top ?? null);
  const before = await anchor();
  await page.setViewportSize({ width: 1280, height: 600 });
  await settle(page);
  const afterTop = await anchorTop();
  await page.setViewportSize({ width: 1280, height: 900 });
  await settle(page);
  const afterDock = await anchorTop();
  evidence.reading = { before, afterTop, afterDock };
  assert.ok(afterTop !== null && Math.abs(afterTop - before) <= 2, `reading line held going to the top: ${JSON.stringify(evidence.reading)}`);
  assert.ok(afterDock !== null && Math.abs(afterDock - before) <= 2, `reading line held going to the dock: ${JSON.stringify(evidence.reading)}`);
  await expect(page.locator('.asta-shell')).toHaveAttribute('data-follow-state', 'escaped');
  await page.screenshot({ path: path.join(root, 'actor-dock-reading.png') });

  // Back to the bottom for the callers that follow.
  await page.reload();
  await expect(page.locator('.asta-message-row').first()).toBeVisible();
  await settle(page);
  fs.writeFileSync(path.join(root, 'actor-place.json'), JSON.stringify(evidence, null, 2));
}

module.exports = { exercise };
