const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');

async function instrument(page) {
  await page.addInitScript(() => {
    window.__astaDraws = [];
    const original = WebGL2RenderingContext.prototype.drawArrays;
    WebGL2RenderingContext.prototype.drawArrays = function (...args) {
      if (this.canvas.classList.contains('asta-actor')) {
        window.__astaDraws.push(performance.now());
        if (window.__astaDraws.length > 1000) window.__astaDraws.shift();
      }
      return original.apply(this, args);
    };
  });
}
async function measure(page, root) {
  const actor = page.locator('.asta-actor');
  await actor.click();
  const result = await page.evaluate(async () => {
    const start = performance.now();
    await new Promise(resolve => setTimeout(resolve, 4000));
    const end = performance.now();
    const draws = window.__astaDraws.filter(time => time >= start && time <= end);
    const intervals = draws.slice(1).map((time, i) => time - draws[i]).sort((a, b) => a - b);
    const canvas = document.querySelector('.asta-actor');
    const gl = canvas.getContext('webgl2'); const debug = gl.getExtension('WEBGL_debug_renderer_info');
    const rect = canvas.getBoundingClientRect();
    const edge = document.querySelector('.asta-header-edge');
    return { durationMs: end - start, drawCount: draws.length, fps: draws.length * 1000 / (end - start), medianFrameMs: intervals[Math.floor(intervals.length / 2)], p95FrameMs: intervals[Math.floor(intervals.length * .95)], renderer: debug ? gl.getParameter(debug.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER), actor: { width: rect.width, height: rect.height, pixels: [canvas.width, canvas.height] }, header: { width: edge.width, height: edge.height, cssWidth: edge.clientWidth, cssHeight: edge.clientHeight } };
  });
  fs.writeFileSync(path.join(root, 'performance.json'), JSON.stringify(result, null, 2));
  assert.ok(result.drawCount > 0, 'Actual WebGL draw calls must run');
  assert.ok(Math.abs(result.actor.width - 156) < 1); assert.ok(Math.abs(result.actor.height - 100.1) < 1);
  assert.ok(result.header.width <= Math.ceil(result.header.cssWidth * .25));
  assert.ok(result.header.height <= Math.ceil(result.header.cssHeight * .25));
  const first = await actor.screenshot(); await actor.press('Enter');
  const second = await actor.screenshot(); assert.notDeepEqual(first, second, 'Poke and animation must change the rendered pixels');
  fs.writeFileSync(path.join(root, 'actor-before.png'), first); fs.writeFileSync(path.join(root, 'actor-poke.png'), second);
  return result;
}
module.exports = { instrument, measure };
