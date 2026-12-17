import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { transformSync } from 'esbuild';
import { parse } from '@vue/compiler-sfc';

const source = (path) => readFileSync(new URL(`../../static/src/${path}`, import.meta.url), 'utf8');
function load(path, dependencies = {}) {
  const { code } = transformSync(source(path), { loader: 'ts', format: 'cjs' });
  const mod = { exports: {} };
  new Function('module', 'require', code)(mod, (id) => dependencies[id]);
  return mod.exports;
}
const { fileNameParts } = load('utils/fileNameParts.ts');
const { statusWidths } = load('components/input/statusWidths.ts');

for (const [name, head, tail, extension] of [
  ['2026预算最终版.xlsx', '2026预算', '最终版', '.xlsx'],
  ['截屏2026-12-18 03.33.16.png', '截屏2026-12-18 03.33', '.16', '.png'],
  ['src/types/SomeModule.d.ts', 'src/types/SomeMod', 'ule', '.d.ts'],
  ['C:\\v1.2\\bundle123.TAR.GZ', 'C:\\v1.2\\bundle', '123', '.TAR.GZ'],
  ['目录.v2/README', '目录.v2/REA', 'DME', ''],
  ['.gitignore', '.gitign', 'ore', ''],
  ['.env.local', '.', 'env', '.local'],
  ['a.js', '', 'a', '.js'],
  ['a.b/c', 'a.b/', 'c', ''],
  ['前缀👩‍💻e\u0301好.txt', '前缀', '👩‍💻e\u0301好', '.txt'],
  ['', '', '', '']
]) {
  test(`lossless file label: ${name}`, () => {
    const parts = fileNameParts(name);
    assert.deepEqual(parts, { head, tail, extension });
    assert.equal(parts.head + parts.tail + parts.extension, name);
  });
}

const items = [
  { priority: 'other', width: 100 },
  { priority: 'branch', width: 90 },
  { priority: 'approval', width: 80 },
  { priority: 'stats', width: 70 }
];
test('normal, four successive clipping stages, extremely narrow and restored', () => {
  assert.deepEqual(statusWidths(items, 400), [100, 90, 80, 70]);
  assert.deepEqual(statusWidths(items, 300), [60, 90, 80, 70]);
  assert.deepEqual(statusWidths(items, 250), [32, 68, 80, 70]);
  assert.deepEqual(statusWidths(items, 200), [32, 32, 66, 70]);
  assert.deepEqual(statusWidths(items, 150), [32, 32, 32, 54]);
  assert.deepEqual(statusWidths(items, 100), [25, 25, 25, 25]);
  assert.deepEqual(statusWidths(items, 340), [100, 90, 80, 70]);
  assert.deepEqual(statusWidths([], 20), []);
});

test('all combinations fit, shrink monotonically and exhaust lower priorities first', () => {
  const all = [...items, { priority: 'other', width: 21 }, { priority: 'approval', width: 97 }];
  for (let mask = 1; mask < 1 << all.length; mask++) {
    const active = all.filter((_, i) => mask & (1 << i));
    let prev = active.map((item) => item.width);
    for (let available = 500; available >= 0; available--) {
      const widths = statusWidths(active, available);
      const sum = widths.reduce((a, b) => a + b, 0);
      assert.ok(sum <= available + 1e-6);
      widths.forEach((width, i) => {
        assert.ok(width >= -1e-6 && width <= prev[i] + 1e-6);
        if (width >= active[i].width - 1e-6) return;
        const rank = (item) => items.findIndex((entry) => entry.priority === item.priority);
        active.forEach((item, j) => {
          if (rank(item) < rank(active[i])) assert.ok(widths[j] <= 32 + 1e-6);
        });
      });
      prev = widths;
    }
  }
});

test('status markup assigns the intended priorities without clipping menus', () => {
  const { descriptor } = parse(source('components/input/InputComposer.vue'));
  const template = descriptor.template.content;
  for (const [label, rank] of [
    ['projectGitSummaryForRender.branch', 'branch'], ['input.planApprovalPending', 'approval'],
    ['shell.pendingApproval', 'approval'], ['input.terminalsRunning', 'other'],
    ['input.subAgentCount', 'other'], ['input.goalModeRunning', 'other'],
    ['floating-project-status__stats', 'stats']
  ]) {
    const before = template.slice(0, template.indexOf(label));
    assert.ok(template.includes(label));
    assert.equal([...before.matchAll(/data-status="(\w+)"/g)].at(-1)?.[1], rank);
  }
  const css = descriptor.styles.map((s) => s.content).join('\n');
  assert.doesNotMatch(css.match(/\.floating-project-status__menu-wrap\s*\{[^}]+}/)[0], /overflow/);
  assert.match(css, /\.floating-project-status__terminal\s*\{[^}]*overflow: hidden/);
});

test('resize observer recomputes from original widths after adding and removing controls', () => {
  const { vStatusLayout } = load('components/input/statusLayout.ts', { './statusWidths': { statusWidths } });
  const observed = new Set();
  let notify;
  const original = globalThis.ResizeObserver;
  globalThis.ResizeObserver = class {
    constructor(callback) { notify = callback; }
    observe(node) { observed.add(node); }
    unobserve(node) { observed.delete(node); }
    disconnect() { observed.clear(); }
  };
  try {
    const labels = items.map(({ priority, width }, index) => {
      const slot = { dataset: { status: priority }, style: {}, parentElement: index < 2 ? 'left' : 'right' };
      return { offsetWidth: width, closest: () => slot };
    });
    let visible = labels.slice();
    const bar = { querySelectorAll: () => visible, style: { setProperty() {} } };
    const resize = (width) => notify([{ target: bar, contentRect: { width } }]);
    const widths = () => visible.map((label) => parseFloat(label.closest().style.width));
    vStatusLayout.mounted(bar);
    resize(274);
    assert.deepEqual(widths(), [32, 68, 80, 70]);
    visible = labels.filter((_, i) => i !== 2);
    vStatusLayout.updated(bar);
    assert.equal(observed.has(labels[2]), false);
    notify([{ target: labels[0] }]);
    assert.deepEqual(widths(), [96, 90, 70]);
    labels[3].offsetWidth = 90;
    notify([{ target: labels[3] }]);
    assert.deepEqual(widths(), [76, 90, 90]);
    visible = labels.slice();
    vStatusLayout.updated(bar);
    resize(480);
    assert.deepEqual(widths(), [100, 90, 80, 90]);
    vStatusLayout.beforeUnmount(bar);
    assert.equal(observed.size, 0);
  } finally {
    if (original) globalThis.ResizeObserver = original;
    else delete globalThis.ResizeObserver;
  }
});
