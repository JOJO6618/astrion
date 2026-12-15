import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { build } from 'vite';
import vue from '@vitejs/plugin-vue';
import { chromium } from 'playwright';

// Compile the production SFCs in memory. No Host session, provider or network is needed.
const entry = resolve('test/2026-12-01_Ultra模式/virtual-slider-entry.js');
const fixture = `
import { createApp, h, reactive } from 'vue';
import Slider from '${resolve('static/src/components/input/EffortSlider.vue')}';
const state = window.fixture = reactive({ level: 'high', dimmed: true, changes: 0, toggles: 0, selected: false, locked: false, agent: true });
const app = createApp({render: () => h(Slider, {
  stops: ['none','low','medium','high','xhigh','max'], modelValue: state.level,
  ultraAvailable: state.agent, ultraSelected: state.selected, disabled: state.locked, dimmed: state.dimmed,
  'onUpdate:modelValue': level => { state.level = level; state.dimmed = false; state.changes++; },
  onToggleUltra: () => { state.selected = !state.selected; state.toggles++; }
})});
app.config.globalProperties.$t = key => key;
app.mount('#app');`;
const result = await build({
  configFile: false,
  publicDir: false,
  logLevel: 'error',
  define: { 'process.env.NODE_ENV': JSON.stringify('production') },
  plugins: [
    vue(),
    {
      name: 'fixture',
      resolveId(id) {
        if (id === entry) return id;
        if (id === '@/locales') return '\0' + id;
      },
      load(id) {
        if (id === entry) return fixture;
        if (id === '\0@/locales') return 'export const t = key => key';
      }
    }
  ],
  build: { write: false, lib: { entry, name: 'Fixture', formats: ['iife'] } }
});
const output = (Array.isArray(result) ? result[0] : result).output;
const browser = await chromium.launch(process.platform === 'darwin' ? { channel: 'chrome' } : {});
async function check(reducedMotion) {
  const page = await browser.newPage({ reducedMotion });
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.setContent('<main id="app" style="width:300px;margin:40px"></main>');
  for (const file of output) {
    if (file.type === 'asset' && file.fileName.endsWith('.css'))
      await page.addStyleTag({ content: file.source });
    if (file.type === 'chunk') await page.addScriptTag({ content: file.code });
  }
  assert.deepEqual(errors, []);
  page.setDefaultTimeout(4000);
  const track = page.getByRole('slider');
  const box = await track.boundingBox();
  const x = box.x + box.width * 0.6,
    y = box.y + box.height / 2;
  async function pull(distance, cancel = false) {
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + 2, y + distance, { steps: 6 });
    if (cancel) await track.dispatchEvent('pointercancel', { pointerId: 1 });
    await page.mouse.up();
  }
  await pull(35);
  await pull(65, true);
  assert.equal(await page.evaluate(() => window.fixture.toggles), 0);
  // Sample the rendered center, since independent CSS scale can move a translated knob
  // even when the effort, transform string and fill endpoint all stay unchanged.
  const knob = track.locator('.knob');
  const initial = await knob.boundingBox();
  const center = initial.x + initial.width / 2;
  const measureDrift = () => knob.evaluate(async (element, expected) => {
    let drift = 0;
    const start = performance.now();
    do {
      await new Promise(requestAnimationFrame);
      const rect = element.getBoundingClientRect();
      drift = Math.max(drift, Math.abs(rect.left + rect.width / 2 - expected));
    } while (performance.now() - start < 900);
    return drift;
  }, center);
  await pull(60);
  const enterDrift = await measureDrift();
  await page.waitForFunction(() =>
    document.querySelector('.s-rim')?.style.strokeDasharray.startsWith('50')
  );
  assert.deepEqual(
    await page.evaluate(() => [
      window.fixture.selected,
      window.fixture.dimmed,
      window.fixture.changes
    ]),
    [true, true, 0]
  );
  await page.evaluate(() => {
    window.fixture.locked = true;
  });
  await pull(62);
  const exitDrift = await measureDrift();
  console.log(`${reducedMotion} horizontal drift (px): enter=${enterDrift}, exit=${exitDrift}`);
  assert.ok(enterDrift < 0.1 && exitDrift < 0.1, 'Vertical release moved the knob sideways');
  await page.waitForFunction(() => document.querySelector('.s-rim')?.style.opacity === '0');
  assert.deepEqual(await page.evaluate(() => [window.fixture.selected, window.fixture.changes]), [
    false,
    0
  ]);
  await track.focus();
  await page.keyboard.press('ArrowDown');
  assert.equal(await page.evaluate(() => window.fixture.selected), true);
  await page.evaluate(() => {
    window.fixture.locked = false;
  });
  await page.mouse.click(box.x + box.width - 10, y);
  assert.deepEqual(
    await page.evaluate(() => [
      window.fixture.level,
      window.fixture.selected,
      window.fixture.changes
    ]),
    ['max', true, 1]
  );
  await page.evaluate(() => {
    window.fixture.agent = false;
    window.fixture.selected = false;
  });
  await track.focus();
  await page.keyboard.press('ArrowDown');
  assert.equal(await page.locator('.ultra-layer').count(), 0);
  assert.equal(await page.evaluate(() => window.fixture.selected), false);
  assert.deepEqual(errors, []);
  console.log(
    'Slider contract passed: cancel, threshold, wrap, drain, default effort, running task, keyboard, Chat.'
  );
  await page.close();
}
try {
  await check('no-preference');
  await check('reduce');
} finally {
  await browser.close();
}
