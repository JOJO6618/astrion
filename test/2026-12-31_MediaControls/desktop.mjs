import assert from 'node:assert/strict';

const video = '<show_media src="https://fixture.test/movie.webm" title="Asta" />';
const audio =
  '<show_media src="https://fixture.test/voice.wav" title="Voice" poster="https://fixture.test/cover.png" />';
const box = async (locator) => {
  const rect = await locator.boundingBox();
  assert.ok(rect);
  return rect;
};

async function centered(button, size) {
  const rect = await box(button);
  const icon = await box(button.locator('.ui-icon'));
  assert.equal(rect.width, size);
  assert.equal(rect.height, size);
  assert.ok(Math.abs(rect.x + rect.width / 2 - icon.x - icon.width / 2) < 0.1);
  assert.ok(Math.abs(rect.y + rect.height / 2 - icon.y - icon.height / 2) < 0.1);
  assert.equal((await button.textContent()).trim(), '');
  assert.match(
    await button.locator('.ui-icon').evaluate((el) => getComputedStyle(el).maskImage),
    /svg/
  );
}

export async function checkMediaControls(t, page, update, group) {
  page.setDefaultTimeout(5000);
  const film = page.locator('.film');
  const seek = film.locator('.timeline');
  const volume = page.locator('.volume input');
  const trigger = film.locator('.volume-trigger');
  const visible = async (shown) =>
    page.waitForFunction((on) => {
      const style = getComputedStyle(document.querySelector('.film .controls'));
      return style.opacity === (on ? '1' : '0') && (style.pointerEvents !== 'none') === on;
    }, shown);
  await t.test('gallery and lightbox use the same centered SVG in both directions', async () => {
    await page.evaluate(() => window.fixture.setMediaLayout('gallery'));
    await update(group);
    await page.locator('.rail').hover();
    await page.locator('.rail').evaluate((el) => {
      el.scrollLeft = 190;
    });
    await page.locator('.nav.previous').waitFor();
    await centered(page.locator('.nav.previous'), 32);
    await centered(page.locator('.nav.next'), 32);
    await page.locator('.photo').nth(1).click();
    await centered(page.locator('.media-step.large.previous'), 44);
    await centered(page.locator('.media-step.large:not(.previous)'), 44);
    await page.keyboard.press('Escape');
    await update('clear');
  });
  await t.test(
    'hover, whole-width seek and fixed-rate buttons do not move the title or track',
    async () => {
      await page.mouse.move(1, 1);
      await update(`${video}\n\n${audio}`);
      await page.waitForFunction(() =>
        [...document.querySelectorAll('video,audio')].every((m) => m.duration > 0)
      );
      await visible(false);
      await film.hover();
      await visible(true);
      const width = (await box(film)).width;
      const first = await box(seek);
      assert.equal(width - first.width, 28);
      assert.equal(first.height, 28);
      assert.equal(await film.locator('button').count(), 3);
      assert.equal(await film.locator('video').evaluate((v) => v.controls), false);
      await centered(film.locator('.play-toggle'), 32);
      for (const item of ['.film', '.audio .player']) {
        const rate = page.locator(`${item} .speed`);
        const before = await box(rate);
        assert.equal(before.width, 40);
        for (const value of ['1.25×', '1.5×', '2×', '0.75×', '1×']) {
          await rate.click();
          assert.equal((await rate.textContent()).trim(), value);
          assert.deepEqual(await box(rate), before);
        }
      }
      assert.deepEqual(await box(seek), first);
      assert.equal(
        (await box(page.locator('.audio .title'))).x,
        (await box(page.locator('.audio .timeline'))).x
      );
      await page.mouse.move(1, 1);
      await visible(false);
      await film.locator('.play-toggle').focus();
      await page.keyboard.press('Tab');
      await visible(true);
      await page.keyboard.press('ArrowRight');
      await film.hover();
      await page.mouse.move(first.x + first.width * 0.3, first.y + 14);
      await page.mouse.down();
      await page.mouse.move(first.x + first.width * 0.75, first.y + 14, { steps: 5 });
      await page.mouse.move(first.x + first.width * 0.75, first.y + 80);
      await visible(true);
      await page.mouse.up();
      const actual = await film.evaluate((el) => {
        const media = el.querySelector('video');
        const input = el.querySelector('.timeline input');
        return {
          duration: media.duration,
          time: media.currentTime,
          seekable: media.seekable.length ? [media.seekable.start(0), media.seekable.end(0)] : [],
          buffered: media.buffered.length ? media.buffered.end(0) : 0,
          state: media.readyState,
          value: input.value,
          progress: el.querySelector('.timeline').style.cssText,
          disabled: input.disabled,
          max: input.max
        };
      });
      assert.ok(Math.abs(actual.time - actual.duration * 0.75) < 0.08, JSON.stringify(actual));
      await visible(false);
    }
  );
  await t.test(
    'click opens volume above its trigger, vertical drag never seeks the video',
    async () => {
      await film.hover();
      await visible(true);
      const before = await box(seek);
      const original = await film.locator('video').evaluate((el) => el.currentTime);
      await trigger.hover();
      assert.equal(await volume.count(), 0);
      await trigger.click();
      await page.waitForSelector('.ui-popover:not(.is-entering) .volume');
      const anchor = await box(trigger);
      const panel = await box(page.locator('.ui-popover'));
      const slider = await box(volume);
      const desiredX = anchor.x + (anchor.width - panel.width) / 2;
      const clampedX = Math.min(
        page.viewportSize().width - 12 - panel.width,
        Math.max(12, desiredX)
      );
      assert.ok(Math.abs(panel.x - clampedX) < 0.2, JSON.stringify({ anchor, panel }));
      assert.ok(
        Math.abs(anchor.y - panel.y - panel.height - 5) < 0.2,
        JSON.stringify({ anchor, panel })
      );
      assert.ok(slider.height > slider.width * 2);
      assert.deepEqual(await box(seek), before);
      await page.mouse.move(slider.x + slider.width / 2, slider.y + slider.height * 0.15, {
        steps: 5
      });
      await page.mouse.down();
      await page.mouse.move(slider.x + slider.width / 2, slider.y + slider.height * 0.75, {
        steps: 8
      });
      await page.mouse.up();
      const state = await film.locator('video').evaluate((v) => [v.volume, v.currentTime]);
      assert.ok(Math.abs(state[0] - 0.25) < 0.04, `volume ${state[0]}`);
      assert.equal(state[1], original);
      await page.locator('.volume-popup button').click();
      assert.equal(await film.locator('video').evaluate((v) => v.muted), true);
      await page.keyboard.press('Escape');
      await volume.waitFor({ state: 'detached' });
      await trigger.click();
      await volume.waitFor();
      await page.mouse.move(1, 1);
      const status = await film.evaluate((el) => ({
        focused: document.querySelector(':focus-visible')?.className,
        hover: el.matches(':hover'),
        open: el.querySelector('.volume-trigger').getAttribute('aria-expanded'),
        focusType: document.activeElement?.type
      }));
      assert.equal(status.open, 'false', JSON.stringify(status));
      await volume.waitFor({ state: 'detached' });
      await visible(false);
    }
  );
  await t.test(
    'short audio and video advance in between timeupdate events, including a fractional waveform bar',
    async () => {
      for (const selector of ['.film', '.audio .player']) {
        const node = page.locator(selector);
        await node.hover();
        await node.locator('.play-toggle').click();
        if (selector.includes('audio')) await page.locator('.wave .played').waitFor();
        await page.waitForFunction(
          (s) => !document.querySelector(`${s} :is(video,audio)`).paused,
          selector
        );
        const progress = await node.evaluate(async (el) => {
          const track = el.querySelector('.timeline');
          const media = el.querySelector('video,audio');
          const samples = new Set();
          let updates = 0;
          const count = () => updates++;
          media.addEventListener('timeupdate', count);
          for (let i = 0; i < 10; i++) {
            await new Promise((resolve) => requestAnimationFrame(resolve));
            samples.add(track.style.getPropertyValue('--played'));
          }
          media.removeEventListener('timeupdate', count);
          return [
            samples.size,
            updates,
            track.querySelector('.played')?.getBoundingClientRect().width || 0
          ];
        });
        assert.ok(progress[0] > progress[1] + 2, JSON.stringify(progress));
        if (selector.includes('audio')) assert.ok(progress[2] > 0);
        await node.locator('.play-toggle').click();
      }
      await update('finished');
    }
  );
}

export async function checkTouchMedia(page, update) {
  page.setDefaultTimeout(5000);
  await update(`${video}\n\n${audio}`);
  assert.equal(await page.evaluate(() => matchMedia('(hover: none)').matches), true);
  const film = page.locator('.film');
  const controls = film.locator('.controls');
  const surface = await box(film.locator('video'));
  const row = await box(controls);
  assert.ok(row.y >= surface.y + surface.height);
  assert.equal(await controls.evaluate((el) => getComputedStyle(el).opacity), '1');
  assert.equal(await film.locator('.volume-trigger').isVisible(), false);
  const title = await box(page.locator('.video figcaption'));
  assert.ok(Math.abs(title.x + title.width / 2 - (row.x + row.width / 2)) < 0.2);
  assert.equal(
    await page.locator('.video figcaption').evaluate((el) => getComputedStyle(el).textAlign),
    'center'
  );
  for (const which of ['.film', '.audio .player']) {
    const item = page.locator(which);
    const speed = item.locator('.speed');
    const before = await box(speed);
    assert.equal(before.width, 52);
    assert.equal(before.height, 44);
    await speed.tap();
    assert.deepEqual(await box(speed), before);
    assert.equal((await speed.textContent()).trim(), '1.25×');
    await centered(item.locator('.play-toggle'), 44);
    assert.equal(
      await speed.evaluate((e) => getComputedStyle(e).backgroundColor),
      'rgba(0, 0, 0, 0)'
    );
  }
  await film.locator('.play-toggle').tap();
  await page.waitForFunction(() => document.querySelector('video').currentTime > 0);
  assert.equal(await controls.evaluate((el) => getComputedStyle(el).opacity), '1');
  await update('finished');
}
