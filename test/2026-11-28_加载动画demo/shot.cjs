const { chromium } = require('playwright');
const path = require('path');
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage({ viewport: { width: 1150, height: 720 } });
  const errs = [];
  p.on('pageerror', (e) => errs.push(String(e)));
  await p.goto('file://' + path.join(__dirname, 'demo.html'));
  await p.waitForTimeout(400);
  await p.click('#pauseBtn');
  for (const ph of [0.0, 0.08, 0.2, 0.4, 0.6]) {
    await p.$eval('#phase', (el, v) => { el.value = v; el.dispatchEvent(new Event('input')); }, ph);
    await p.waitForTimeout(50);
    await (await p.$('#big')).screenshot({ path: path.join(__dirname, 'shots', `phase-${ph}.png`) });
  }
  await p.screenshot({ path: path.join(__dirname, 'shots', 'full.png') });
  console.log('errors:', errs);
  await b.close();
})();
