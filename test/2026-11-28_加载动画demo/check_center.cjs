// 逐相位采样六边形中心高度，检查空中轨迹是否平滑（无抖动）
const { chromium } = require('playwright');
const path = require('path');
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage();
  await p.goto('file://' + path.join(__dirname, 'demo.html'));
  await p.click('#pauseBtn');
  for (const rot of ['60°/跳', '120°/跳', '180°/跳', '360°/跳']) {
    await p.click(`#rotBtns >> text=${rot}`);
    const ys = [];
    for (let i = 0; i <= 400; i++) {
      const ph = 0.25 + (0.73 * i) / 400; // 只看腾空段
      await p.$eval('#phase', (el, v) => { el.step = 'any'; el.value = v; el.dispatchEvent(new Event('input')); }, ph);
      const d = await p.$eval('#big .ast-hex', (el) => el.getAttribute('d'));
      const nums = d.match(/-?[\d.]+/g).map(Number);
      let sy = 0; for (let k = 1; k < nums.length; k += 2) sy += nums[k];
      ys.push(sy / (nums.length / 2));
    }
    // 二阶差分：抛物线应近似常数，抖动会造成大的偏差
    const d2 = ys.slice(2).map((y, i) => y - 2 * ys[i + 1] + ys[i]);
    const mean = d2.reduce((a, c) => a + c, 0) / d2.length;
    const dev = Math.max(...d2.map((v) => Math.abs(v - mean)));
    // 速度符号变化次数（正常抛物线只有 1 次：上升→下降）
    let flips = 0;
    for (let i = 2; i < ys.length; i++) {
      const a = ys[i - 1] - ys[i - 2], c = ys[i] - ys[i - 1];
      if (Math.sign(a) !== Math.sign(c) && Math.abs(c) > 1e-3) flips++;
    }
    console.log(rot.padEnd(8), '速度换向次数', flips, ' 二阶差分最大偏差', dev.toFixed(4));
  }
  await b.close();
})();
