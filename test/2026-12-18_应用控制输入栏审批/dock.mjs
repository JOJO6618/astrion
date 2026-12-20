import assert from 'node:assert/strict';
import { resolve } from 'node:path';

export const fixtureQuery = {
  app: 'org.astrion.test.DriverComparison',
  title: 'AstrionBenchTarget'
};
const fixturePath = resolve('_experiments/cu-mac/AstrionBenchTarget.app');
const options = [
  /(?:不允许|Don’t allow)/,
  /(?:本对话允许|This conversation)/,
  /(?:以后都允许|Always allow)/
];

// A new Asta turn always resolves the window and control in its own session.
export function fixtureClick(step, outputs, prefix) {
  if (!outputs[`${prefix}-list`]) return step(`${prefix}-list`, 'list', fixtureQuery);
  const matches = outputs[`${prefix}-list`].apps
    ?.filter((app) => app.bundle_id === fixtureQuery.app)
    .flatMap((app) => app.windows.filter((win) => win.title === fixtureQuery.title));
  if (matches?.length !== 1) return;
  const { window_ref } = matches[0];
  if (!outputs[`${prefix}-snap`]) return step(`${prefix}-snap`, 'snapshot', { window_ref });
  const buttons = outputs[`${prefix}-snap`].elements?.filter((e) => e.label === 'Increment');
  if (buttons?.length === 1 && buttons[0].element_ref && !outputs[`${prefix}-click`]) {
    return step(`${prefix}-click`, 'click', { window_ref, element_ref: buttons[0].element_ref });
  }
}

export async function checkApplicationDock(page, scope, choice, asta = false) {
  const actor = asta ? 'Asta' : 'Agent';
  const composer = page.locator(
    asta ? '.asta-compose.stadium-input-wrapper' : '.stadium-input-wrapper'
  );
  const dock = composer.locator(':scope > .composer-approval-dock');
  const prompt = dock.locator('.tool-approval-panel .approval-application');
  const restore = composer.locator(
    asta ? '.asta-approval-restore' : 'button[data-status="approval"]'
  );
  const summary = () =>
    page.evaluate((args) => window.astrionComputer.manage('summary', args), scope);
  await prompt.waitFor();
  assert.equal(await page.locator('.composer-approval-dock').count(), 1);
  assert.equal(await page.locator('.cu-request').count(), 0);
  const editor = asta ? 'textarea.asta-compose-text' : '.stadium-input-tiptap';
  assert.equal(await composer.locator(`.stadium-shell ${editor}`).count(), 1);
  assert.equal(await dock.locator('.approval-review').count(), 0);
  const request = (await summary()).approval;
  assert(request?.id && request.name, `${actor} has no pending app`);
  assert.equal(request.path, fixturePath);
  assert.equal(request.bundle, fixtureQuery.app);
  const checkIdentity = async () => {
    assert((await prompt.locator('.approval-application-name').innerText()).includes(request.name));
    assert.deepEqual(await prompt.locator('.approval-path').allTextContents(), [
      request.bundle,
      request.path
    ]);
    assert.equal((await summary()).approval?.id, request.id);
  };
  await checkIdentity();
  await dock.locator('.approval-collapse').click();
  await restore.waitFor();
  await dock.waitFor({ state: 'detached' });
  assert.equal((await summary()).approval?.id, request.id);
  await restore.click();
  await prompt.waitFor();
  await restore.waitFor({ state: 'detached' });
  await checkIdentity();
  const buttons = prompt.locator('.approval-actions .approval-btn');
  assert.equal(await buttons.count(), 3);
  for (const [i, label] of options.entries()) {
    assert.match(await buttons.nth(i).innerText(), label);
    assert.equal(
      await buttons.nth(i).evaluate((b) => b.classList.contains('approval-btn--allow')),
      i === 1
    );
  }
  await buttons.nth(choice).click();
  await dock.waitFor({ state: 'detached' });
  assert.equal(await restore.count(), 0);
  assert.equal((await summary()).approval, undefined);
  console.log(
    `${actor} composer: verified fixture identity, collapse, restore, choice ${choice} and dismissal`
  );
}

export async function checkGrant(settings, owner) {
  await settings.waitForFunction(async () => (await window.astrionShell.identity()).visible, null, {
    timeout: 9000
  });
  const config = await settings.evaluate(() => window.astrionComputer.manage('settings', {}));
  assert.equal(config.grants.length, 1);
  const [grant] = config.grants;
  assert.equal(grant.bundle, fixtureQuery.app);
  assert.equal(grant.owner, owner);
  const row = settings.locator('.cu-settings .cu-grant').filter({ hasText: fixtureQuery.app });
  await row.waitFor({ timeout: 9000 });
  assert.match(
    await row.locator('.cu-summary-line .stg-row-desc').innerText(),
    options[owner === '*' ? 2 : 1]
  );
  const details = owner === '*' ? [grant.bundle] : [grant.bundle, JSON.parse(owner).join(' / ')];
  assert.deepEqual(await row.locator(':scope > .stg-row-desc').allTextContents(), details);
  const labels = await settings
    .locator('[data-cu-permission] button')
    .evaluateAll((list) => list.map((b) => b.ariaLabel));
  assert.equal(labels.length, 2);
  assert.match(labels[0], /辅助功能|Accessibility/);
  assert.match(labels[1], /屏幕录制|Screen recording/);
  assert(!labels.some((label) => /[·•⋅]/.test(label)));
  await row
    .locator('..')
    .getByRole('button', { name: /撤销|Revoke/ })
    .click();
  await row.waitFor({ state: 'detached' });
  const after = await settings.evaluate(() => window.astrionComputer.manage('settings', {}));
  assert.equal(after.grants.length, 0);
  console.log(
    `settings: ${owner === '*' ? 'persistent' : 'session'} grant, separate fields and revocation verified`
  );
}
