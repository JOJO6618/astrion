// 边滚边跳校验：①角速度在整个周期连续、落地不归零 ②贴地段描边外沿贴住地面（不穿地/不悬空）
const { chromium } = require('playwright');
const path = require('path');
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage({ viewport: { width: 1150, height: 720 } });
  await p.goto('file://' + path.join(__dirname, 'demo.html'));
  await p.click('#pauseBtn');
  for (const preset of ['Q弹', '旧版对比']) {
    await p.click(`#presets >> text=${preset}`);
    const r = await p.evaluate(() => {
      const { computeFrame, params } = window.__astrionDemo;
      const P = params.period, N = 2000, dt = P / N;
      const w = [], gaps = [];
      for (let i = 0; i <= N; i++) {
        const t = 3 * P + i * dt; // 取第 4 个周期，覆盖"上一跳空中 → 落地 → 起跳"
        const a = computeFrame(t), b2 = computeFrame(t + dt);
        w.push({ u: a.phase, w: (b2.theta - a.theta) / dt });
        if (a.phase < params.contact) {
          const ys = a.hexD.match(/-?[\d.]+/g).map(Number).filter((_, k) => k % 2);
          gaps.push(340 - (Math.max(...ys) + 6));
        }
      }
      const ws = w.map((x) => x.w);
      const mean = (params.rot / P);
      const near = (u0) => w.reduce((best, x) => Math.abs(x.u - u0) < Math.abs(best.u - u0) ? x : best).w / mean;
      return {
        mean: mean.toFixed(1),
        min: (Math.min(...ws) / mean).toFixed(3), max: (Math.max(...ws) / mean).toFixed(3),
        atLand: near(0.001).toFixed(3), atTakeoff: near(params.contact + 0.001).toFixed(3),
        gapMin: Math.min(...gaps).toFixed(2), gapMax: Math.max(...gaps).toFixed(2)
      };
    });
    console.log(`[${preset}] 平均角速度 ${r.mean}°/s；角速度/平均：最小 ${r.min} 最大 ${r.max}，落地瞬间 ${r.atLand}，起跳瞬间 ${r.atTakeoff}；贴地段离地 ${r.gapMin} ~ ${r.gapMax}`);
  }
  await p.click('#presets >> text=Q弹');
  for (const ph of [0.96, 0, 0.04, 0.084, 0.15, 0.22, 0.3]) {
    await p.$eval('#phase', (el, v) => { el.step = 'any'; el.value = v; el.dispatchEvent(new Event('input')); }, ph);
    await (await p.$('#big')).screenshot({ path: path.join(__dirname, 'shots', `roll-${ph}.png`) });
  }
  await b.close();
})();
