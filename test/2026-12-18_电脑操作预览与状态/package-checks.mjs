import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { setTimeout as wait } from 'node:timers/promises';

const hash = (value) => createHash('sha256').update(value).digest('hex');
const text = (m) =>
  Array.isArray(m.content) ? m.content.map((p) => p.text || '').join('') : m.content || '';

// Never retain prompts, screenshots, application names or other model input.
export class WireChecks {
  rows = [];
  record(packet, asta, tools, outputs) {
    const messages = packet.messages || [];
    const system = messages
      .filter((m) => ['system', 'developer'].includes(m.role))
      .map(text)
      .join('\n');
    const notices = messages.flatMap((m, i) => {
      if (m.role !== 'user') return [];
      const match = text(m).match(/【电脑操作】本对话已(开启|关闭) computer_use/);
      return match ? [{ i, state: match[1] === '开启' ? 'on' : 'off' }] : [];
    });
    const schema = tools[0]?.function;
    const indices = ['cu-stop-1', 'cu-stop-2'].map((id) =>
      messages.findIndex((m) => m.role === 'tool' && m.tool_call_id === id)
    );
    const batch = messages.findIndex(
      (m) => m.role === 'assistant' && m.tool_calls?.some((call) => call.id === 'cu-stop-1')
    );
    this.rows.push({
      asta,
      count: tools.length,
      actions: schema?.parameters?.properties?.action?.enum?.length,
      schema: hash(JSON.stringify(schema || null)),
      system: hash(system),
      initial: system.match(/本对话的电脑操作当前(已关闭|已开启|状态未确认)/)?.[1],
      notices: notices.map((n) => n.state),
      batchOrdered:
        batch >= 0 &&
        indices.every((i) => i > batch && i < notices.at(-1)?.i) &&
        messages.slice(batch + 1, Math.max(...indices) + 1).every((m) => m.role === 'tool'),
      results: Object.fromEntries(
        Object.entries(outputs).map(([k, v]) => [k, v.success ? 'ok' : v.code])
      )
    });
  }
  check(asta, states, expected) {
    const rows = this.rows.filter((r) => r.asta === asta);
    const last = rows.at(-1);
    assert(last, 'missing model requests');
    console.log(
      'wire',
      JSON.stringify({
        actor: asta ? 'Asta' : 'Agent',
        requests: rows.length,
        initial: last.initial,
        count: last.count,
        actions: last.actions,
        notices: last.notices,
        results: last.results,
        batchOrdered: last.batchOrdered,
        systems: new Set(rows.map((r) => r.system)).size,
        schemas: new Set(rows.map((r) => r.schema)).size
      })
    );
    for (const row of rows) {
      assert.equal(row.count, 1);
      assert.equal(row.actions, 30);
      assert.equal(row.initial, '已关闭');
      assert.equal(row.schema, rows[0].schema);
      assert.equal(row.system, rows[0].system);
      assert.deepEqual(row.notices, states.slice(0, row.notices.length));
    }
    assert.deepEqual(last.notices, states);
    for (const [id, result] of Object.entries(expected)) assert.equal(last.results[id], result, id);
    if (states.includes('off')) assert(last.batchOrdered, 'notice must follow both tool results');
  }
}

// Pixel statistics only for the synthetic, identity-checked single window.
export async function checkAlpha(page) {
  const counts = await page.locator('.cu-pip img').evaluate(async (image) => {
    const src = image.src;
    if (!src.startsWith('data:image/png;base64,iVBOR')) throw Error('Expected a PNG');
    const decoded = new Image();
    decoded.src = src;
    await decoded.decode();
    const canvas = document.createElement('canvas');
    const w = (canvas.width = decoded.naturalWidth);
    const h = (canvas.height = decoded.naturalHeight);
    const ctx = canvas.getContext('2d');
    ctx.drawImage(decoded, 0, 0);
    const { data } = ctx.getImageData(0, 0, w, h);
    const bins = [0, 0, 0];
    for (let i = 3; i < data.length; i += 4) bins[data[i] === 0 ? 0 : data[i] === 255 ? 2 : 1]++;
    return { w, h, bins, corners: [0, w - 1, w * (h - 1), w * h - 1].map((i) => data[4 * i + 3]) };
  });
  console.log('PNG alpha', JSON.stringify(counts));
  assert(counts.bins[0] > 0 && counts.bins[2] > (counts.w * counts.h) / 2);
  assert(counts.corners.every((n) => n < 255));
}

export async function watchContinuity(main) {
  await main.evaluate(() => {
    const original = document.querySelector('.cu-pip img');
    if (!original?.naturalWidth) throw Error('missing decoded window');
    let clears = 0;
    const observer = new MutationObserver((mutations) => {
      for (const mutation of mutations) {
        if ([...mutation.removedNodes].some((node) => node === original || node.contains(original)))
          clears++;
        if (mutation.target === original && !original.getAttribute('src')) clears++;
      }
    });
    observer.observe(document.body, {
      attributes: true,
      attributeFilter: ['src'],
      childList: true,
      subtree: true
    });
    window.finishContinuityCheck = () => {
      observer.disconnect();
      return {
        clears,
        kept: original === document.querySelector('.cu-pip img') && !!original.naturalWidth
      };
    };
  });
}

export async function verifyContinuity(main) {
  const outcome = await main.evaluate(() => window.finishContinuityCheck());
  console.log('screen creation', JSON.stringify(outcome));
  assert.deepEqual(outcome, { clears: 0, kept: true });
}

// Compare data URLs inside each test renderer only. No image is exported.
export async function changedAfterIncrement(page, selector, increment) {
  await wait(500);
  const jpeg = selector === 'img';
  const image = page.locator(selector);
  await image.evaluate((img, jpeg) => {
    const prefix = jpeg ? 'data:image/jpeg;base64,/9j/' : 'data:image/png;base64,iVBOR';
    if (!img.src.startsWith(prefix) || !img.naturalWidth) throw Error('no live source');
    img.previousSource = img.src;
  }, jpeg);
  const start = Date.now();
  await increment();
  await page.waitForFunction(
    (selector) => {
      const img = document.querySelector(selector);
      return (
        img?.previousSource && img.complete && !!img.naturalWidth && img.src !== img.previousSource
      );
    },
    selector,
    { timeout: 10500, polling: 50 }
  );
  await image.evaluate((img) => {
    delete img.previousSource;
  });
  console.log('updated after increment', jpeg ? 'display' : 'window', Date.now() - start, 'ms');
}
