// Offline checks of the captured product runs. No GUI or platform permissions needed.
import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';

const raw = readFileSync(new URL('./results.jsonl', import.meta.url), 'utf8');
const records = raw
  .trim()
  .split('\n')
  .map((line) => JSON.parse(line));
const actions = records.filter((r) => r.case);
const menus = actions.filter((r) => r.depth > 0 && r.layers.includes(101));

function median(values) {
  const sorted = values.toSorted((a, b) => a - b);
  const mid = sorted.length / 2;
  return (sorted[Math.ceil(mid) - 1] + sorted[Math.floor(mid)]) / 2;
}

test('signed product records include three cleanups and a live driver across replacement', () => {
  assert.equal(
    createHash('sha256').update(raw).digest('hex'),
    'd0edb658a91dd403b4270c94311fb1343ee1fb5f60360f1250c0cb1ae138de89'
  );
  assert.equal(actions.length, 12);
  assert.equal(new Set(actions.map((r) => r.case)).size, 11);
  const i = records.findIndex((r) => r.recreated && r.same_driver);
  for (const row of [records[i - 1], records[i + 1]]) {
    assert.equal(row.case, 'pull.point');
    assert.equal(row.focus, 'released');
  }
  assert.equal(
    records.filter((r) => r.cleanup && r.original_front && r.displays_restored).length,
    3
  );
  assert(
    actions.every((r) => r.bound && r.front && r.key && r.timing.key && !r.switched && !r.moved)
  );
});

test('observed open menus, direct commands and sampling bounds remain distinct', () => {
  assert.equal(menus.length, 8);
  assert(menus.every((r) => r.opens === 1 && r.focus === 'released'));
  assert.equal(median(menus.map((r) => r.timing.us)), 3273.5);
  assert.equal(median(menus.map((r) => r.us)), 3760.5);
  for (const { timing } of menus) {
    assert(timing.target > 0 && timing.lower <= timing.us && timing.us <= timing.upper);
  }
  for (const name of ['plain.ax', 'bar.invoke']) {
    const row = actions.find((r) => r.case === name);
    assert(row.success && row.hits === 1 && !row.depth && row.timing.target === 0);
  }
});

test('four real errors opened menus, two preventive refusals did not', () => {
  for (const code of ['target_occluded', 'tool_invocation_failed']) {
    const rows = menus.filter((r) => r.reason === code);
    assert.equal(rows.length, 2);
    for (const r of rows) {
      assert(!r.success && r.reobserve && r.dispatch === 'dispatched_unverified');
      assert(!r.capture && r.refs === 0 && r.captures === 0);
    }
  }
  const blocked = actions.filter((r) => r.dispatch === 'not_dispatched');
  assert.deepEqual(
    blocked.map((r) => r.case),
    ['popup.ax', 'editor.right']
  );
  assert(blocked.every((r) => !r.success && !r.opens && !r.hits && !r.layers.length));
});
