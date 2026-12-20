import assert from 'node:assert/strict';
import { setTimeout as wait } from 'node:timers/promises';

// Functional events only, in the isolated renderer. Do not capture the desktop.
export async function checkSurround(page) {
  const pip = page.locator('.cu-pip');
  const picture = pip.locator('.cu-picture');
  const controls = pip.locator('.cu-surround > .cu-controls');
  assert.equal(await controls.count(), 1);
  assert.equal(await controls.locator('button').count(), 2);
  assert.equal(await picture.locator('.cu-controls').count(), 0);
  assert.equal(await controls.locator('strong').textContent(), 'AstrionBenchTarget');
  const placement = () =>
    pip.evaluate((el) => [el.style.left, el.style.top, el.style.width, el.style.aspectRatio]);
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await page.mouse.move(1, 1);
  await wait(250);
  const initial = await placement();
  await pip.evaluate((el) => {
    el.changes = [];
    el.addEventListener('transitionend', (e) => {
      if (
        e.pseudoElement === '::before' &&
        e.target.matches('.cu-surround') &&
        ['top', 'right', 'left', 'bottom'].includes(e.propertyName)
      )
        el.changes.push(e.propertyName);
    });
  });
  const transitions = async (n) => {
    await page.waitForFunction((n) => document.querySelector('.cu-pip')?.changes.length >= n, n, {
      timeout: 4500
    });
    assert.deepEqual(await pip.evaluate((el) => el.changes.slice(-4).sort()), [
      'bottom',
      'left',
      'right',
      'top'
    ]);
  };
  await picture.hover();
  await transitions(4);
  await controls.locator('.cu-take').hover();
  assert(await pip.evaluate((el) => el.matches(':hover')));
  assert.deepEqual(await placement(), initial);
  await page.mouse.move(1, 1);
  await transitions(8);
  assert.deepEqual(await placement(), initial);
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await picture.hover();
  await wait(350);
  assert.equal(await pip.evaluate((el) => el.changes.length), 8);
  const grip = pip.locator('.cu-grip');
  await grip.hover();
  const point = await grip.evaluate((button) => {
    const rect = button.getBoundingClientRect();
    return [rect.left + rect.width / 2, rect.top + rect.height / 2];
  });
  await page.mouse.down();
  try {
    await page.mouse.move(point[0] + 32, point[1] + 18, { steps: 4 });
  } finally {
    await page.mouse.up();
  }
  const changed = await placement();
  assert.notEqual(changed[2], initial[2]);
  assert.equal(changed[3], initial[3]);
  assert.deepEqual(changed.slice(0, 2), initial.slice(0, 2));
  await grip.press('ArrowLeft');
  assert.notEqual((await placement())[2], changed[2]);
  await grip.press('ArrowRight');
  assert.deepEqual(await placement(), changed);
  await page.emulateMedia({ reducedMotion: null });
  await page.mouse.move(1, 1);
  console.log(
    'surround: all four edges in and out, stable image, control hover, reduced motion, drag and arrow keys'
  );
}
