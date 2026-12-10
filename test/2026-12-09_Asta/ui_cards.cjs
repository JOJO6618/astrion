const assert = require('node:assert/strict');
const path = require('node:path');
const fs = require('node:fs');
const { expect } = require('playwright/test');

async function reveal(page, type) {
  const scroller = page.locator('.asta-scroll');
  await scroller.hover(); await page.mouse.wheel(0, -100);
  await expect(page.locator('.asta-shell')).toHaveAttribute('data-follow-state', 'escaped');
  await scroller.evaluate(el => { el.scrollTop = el.scrollHeight; });
  const card = page.locator(`[data-card-type="${type}"]`).first();
  for (let i = 0; i < 40; i++) {
    if (await card.count()) { await card.evaluate(el => el.scrollIntoView({ block: 'center' })); await page.evaluate(() => new Promise(resolve => requestAnimationFrame(resolve))); return card; }
    await scroller.evaluate(el => { el.scrollTop = Math.max(0, el.scrollTop - 300); });
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  }
  throw new Error('Card not mounted: ' + type);
}
async function inspect(page, card, type) {
  return card.evaluate((element, type) => {
    const css = getComputedStyle(element), action = element.querySelector('button'), actionCss = action && getComputedStyle(action);
    const probe = document.createElement('span'); probe.style.backgroundColor = getComputedStyle(document.body).getPropertyValue(document.body.dataset.theme === 'dark' ? '--badge-bg' : '--highlight'); element.append(probe);
    const bubbleColor = getComputedStyle(probe).backgroundColor; probe.remove();
    return { type, radius: css.borderRadius, padding: css.padding, width: element.getBoundingClientRect().width, border: css.borderWidth, shadow: css.boxShadow, color: css.backgroundColor, bubbleColor, buttonHeight: action?.getBoundingClientRect().height, buttonRadius: actionCss?.borderRadius, buttonColor: actionCss?.backgroundColor, portrait: element.querySelector('img')?.getBoundingClientRect().toJSON() };
  }, type);
}
async function checkWelcome(page, theme, root) {
  const evidence = [];
  for (const type of ['avatar', 'ask_user']) {
    const card = await reveal(page, type); const value = await inspect(page, card, type);
    assert.equal(value.radius, '20px'); assert.equal(value.padding, '10px'); assert.equal(value.border, '0px'); assert.equal(value.shadow, 'none'); assert.equal(value.color, value.bubbleColor); assert.ok(value.width <= 380);
    assert.equal(value.buttonHeight, 40);
    if (type === 'avatar') { assert.equal(value.buttonRadius, '10px'); assert.notEqual(value.buttonColor, value.color); }
    else { await expect(card.locator('.asta-card-question')).toHaveCount(0); await expect(card.locator('.selected svg')).toHaveCSS('visibility', 'visible'); }
    await card.screenshot({ path: path.join(root, `card-${theme}-${type}.png`) }); evidence.push(value);
  }
  fs.writeFileSync(path.join(root, `cards-${theme}.json`), JSON.stringify(evidence, null, 2));
  await page.locator('.asta-scroll').hover(); await page.mouse.wheel(0, 100000);
  await expect(page.locator('.asta-shell')).toHaveAttribute('data-follow-state', 'locked');
}
async function checkExtras(page, root) {
  for (const type of ['settings', 'conversation', 'schedule']) {
    const card = await reveal(page, type); const value = await inspect(page, card, type);
    assert.equal(value.radius, '20px'); assert.equal(value.buttonHeight, 40); assert.equal(value.buttonRadius, '10px');
    await card.screenshot({ path: path.join(root, `card-live-${type}.png`) });
  }
}
module.exports = { checkWelcome, checkExtras };
