import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { setImmediate as flush } from 'node:timers/promises';
import ts from 'typescript';
import * as vue from 'vue';
import { compileScript, parse } from '@vue/compiler-sfc';
import { Policy } from '../../desktop-electron/src/computer-use/policy.js';

const source = (file) => readFileSync(new URL(`../../static/src/${file}`, import.meta.url), 'utf8');
function execute(code, modules = {}, globals = {}) {
  const { outputText } = ts.transpileModule(code, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  });
  const exports = {};
  runInNewContext(outputText, {
    exports,
    require: (key) => modules[key],
    setTimeout,
    clearTimeout,
    ...globals
  });
  return exports;
}

for (const [locale, labels] of [
  ['zh-CN', ['短线', '圆环']],
  ['en-US', ['Rays', 'Ring']]
]) {
  test(`${locale}: settings select sends only the chosen value and both options are searchable`, async () => {
    const computer = execute(source(`locales/${locale}/computer.ts`)).default;
    const t = (key) => computer[key.split('.')[1]] ?? key;
    const policy = new Policy();
    const patches = [];
    const window = new EventTarget();
    const document = new EventTarget();
    const modules = {
      '@/locales': { t },
      '@/utils/desktopPlatform': { isWindowsDesktopShell: () => false },
      '@/app/methods/ui/viewVisibility': { isViewVisible: () => true, onViewVisibilityChange() {} },
      '@/stores/computerUse': {
        async computerRequest(op, args) {
          if (op === 'configure') {
            patches.push({ ...args });
            policy.update(args);
          }
          return policy.config();
        }
      },
      '@/utils/saveQueue': execute(source('utils/saveQueue.ts')),
      '@/components/ui/UiSelect.vue': { default: { name: 'UiSelect' } },
      '@/components/ui/UiErrorIndicator.vue': { default: { name: 'UiErrorIndicator' } },
      '@/components/ui/UiNotice.vue': { default: { name: 'UiNotice' } },
      '@/components/ui/UiSwitch.vue': { default: { name: 'UiSwitch' } },
      vue: { ...vue, onMounted: (fn) => fn(), onBeforeUnmount() {} }
    };
    const { searchSettings } = execute(source('components/settings/settingsNav.ts'), modules);
    for (const label of labels) {
      const result = searchSettings(
        label,
        () => '',
        (s) => s === 'computer'
      );
      assert(result.some((r) => r.anchor === computer.clickEffect));
    }
    const { descriptor } = parse(source('components/settings/tabs/ComputerTab.vue'));
    const script = compileScript(descriptor, { id: 'clicks', inlineTemplate: true });
    const component = execute(script.content, modules, { window, document }).default;
    const render = component.setup({ active: false }, { expose() {} });
    await flush();
    const select = () => {
      const card = render({ $t: t }, []).children[1];
      const row = card.children.find((r) => r.children?.[1]?.props?.label === computer.clickEffect);
      return row.children[1].props;
    };
    modules['@/utils/desktopPlatform'].isWindowsDesktopShell = () => true;
    const windows = component.setup({ active: false }, { expose() {} });
    await flush();
    const panels = windows({ $t: t }, []).children;
    assert.equal(panels[2].type, vue.Comment);
    assert.equal(panels[3].type, vue.Comment);
    assert.equal(select()['model-value'] ?? select().modelValue, 'rays');
    assert.deepEqual(
      Array.from(select().options, (item) => item.label),
      labels
    );
    for (const value of ['ring', 'rays']) {
      select()['onUpdate:modelValue'](value);
      await flush();
      assert.deepEqual(patches.pop(), { clickEffect: value });
      assert.equal(select()['model-value'] ?? select().modelValue, value);
      assert.equal(policy.config().animation, false);
    }
  });
}

function mount() {
  const layers = new Set();
  const store = vue.reactive({
    key: 's',
    available: true,
    conversation: 'one',
    epoch: 1,
    info: { current: 'w' },
    args: () => ({}),
    refresh() {}
  });
  const clock = { now: 10000, reduced: false };
  const acks = [];
  let receive, unmount;
  function element() {
    return {
      style: {},
      children: [],
      animations: [],
      append(child) {
        this.children.push(child);
      },
      remove() {
        layers.delete(this);
      },
      setAttribute() {},
      animate(_frames, options) {
        const { promise, resolve, reject } = Promise.withResolvers();
        const motion = { options, finished: promise, finish: resolve, cancel: reject };
        this.animations.push(motion);
        return motion;
      }
    };
  }
  const shape = element();
  const node = Object.assign(element(), {
    querySelector: () => shape,
    before: (el) => layers.add(el)
  });
  const pointer = vue.shallowRef(node);
  const document = Object.assign(new EventTarget(), { hidden: false, createElement: element });
  const window = Object.assign(new EventTarget(), {
    astrionComputer: {
      listen(fn) {
        receive = fn;
      }
    },
    setInterval: () => 1
  });
  const globals = {
    window,
    document,
    Image: class {
      async decode() {}
    },
    clearInterval() {},
    Date: { now: () => clock.now },
    matchMedia: () => ({ matches: clock.reduced })
  };
  const modules = {
    vue: {
      ...vue,
      onMounted: (fn) => fn(),
      onBeforeUnmount: (fn) => {
        unmount = fn;
      }
    },
    '@/stores/computerUse': {
      useComputerStore: () => store,
      async computerRequest(op, args) {
        if (op === 'ack') acks.push(args.id);
      }
    },
    '@/app/methods/ui/viewVisibility': { isViewVisible: () => true, onViewVisibilityChange() {} },
    './pointerFeedback': execute(source('components/computer-use/pointerFeedback.ts'), {}, globals)
  };
  execute(source('components/computer-use/usePreview.ts'), modules, globals).usePreview(pointer);
  const send = (type, seq, args = {}) =>
    receive({
      type,
      seq,
      key: 's',
      ref: 'w',
      x: 0.2,
      y: 0.4,
      startedAt: 10000,
      ...args
    });
  return { send, layers, shape, document, clock, store, acks, unmount };
}

test('a delayed first frame resumes each press at its native time and skips expired effects', async () => {
  const f = mount();
  f.send('motion', 1);
  const start = f.clock.now;
  f.send('click', 1, { tap: 1, count: 3, startedAt: start });
  f.clock.now += 190;
  f.send('click', 1, { tap: 2, count: 3, startedAt: f.clock.now });
  f.clock.now += 60;
  f.send('click', 1, { tap: 3, count: 3, startedAt: f.clock.now });
  f.clock.now += 17;
  assert.equal(f.layers.size, 0);
  f.send('frame', undefined, { frame: 'pixels', id: 'image' });
  await flush();
  const delays = () => f.shape.animations.map((press) => press.options.delay);
  assert.deepEqual(delays(), [-77, -17]);
  assert.deepEqual(
    [...f.layers].map((layer) => layer.children[0].animations[0].options.delay),
    [-77, -17]
  );
  f.send('motion', 2);
  f.send('click', 2, { tap: 1, count: 1, clickEffect: 'ring', startedAt: f.clock.now - 42 });
  assert.deepEqual(delays(), [-77, -17, -42]);
  const ring = [...f.layers].at(-1).children[0];
  assert.equal(ring.className, 'cu-click-ring');
  assert.equal(ring.animations[0].options.delay, -42);
  assert.deepEqual(f.acks, ['image']);
  f.unmount();
  assert.equal(f.layers.size, 0);
});

test('triple rays overlap, survive subsequent movement and release each layer independently', async () => {
  const f = mount();
  f.send('motion', 1);
  f.send('click', 1, { tap: 1, count: 3, startedAt: f.clock.now });
  f.send('click', 1, { tap: 1, count: 3, startedAt: f.clock.now });
  assert.equal(f.layers.size, 0);
  f.send('frame', undefined, { frame: 'pixels', id: 'image' });
  await flush();
  assert.equal(f.layers.size, 1);
  f.clock.now += 60;
  f.send('click', 1, { tap: 2, count: 3, startedAt: f.clock.now });
  assert.equal(f.layers.size, 2);
  f.clock.now += 60;
  f.send('click', 1, { tap: 3, count: 3, startedAt: f.clock.now });
  const layers = [...f.layers];
  assert.equal(layers.length, 3);
  for (const layer of layers) {
    assert.equal(layer.children.length, 4);
    assert(layer.children.every((part) => part.className === 'cu-click-ray'));
  }
  const timing = layers.map((layer) => layer.children[0].animations[0].options);
  assert(timing.every(({ delay, duration }) => delay === 0 && duration > 0));
  f.send('click', 1, { tap: 3, count: 3, startedAt: f.clock.now });
  assert.equal(f.layers.size, 3);
  f.send('motion', 2, { x: 0.8 });
  f.send('click', 2, { tap: 1, count: 2, clickEffect: 'ring', startedAt: f.clock.now });
  assert.equal(f.layers.size, 4);
  f.send('click', 2, { tap: 2, count: 2, clickEffect: 'ring', startedAt: f.clock.now });
  assert.equal(f.layers.size, 5);
  assert.equal(layers[0].style.left, '20%');
  const rings = [...f.layers].slice(3);
  assert(rings.every((layer) => layer.children[0].className === 'cu-click-ring'));
  assert.equal(rings[0].style.left, '80%');
  for (const part of layers[0].children) part.animations[0].finish();
  await flush();
  assert.equal(f.layers.size, 4);
  assert(!f.layers.has(layers[0]));
  assert.deepEqual(f.acks, ['image']);
  f.unmount();
  assert.equal(f.layers.size, 0);
});

test('hidden, stale, wrong-window and reduced-motion clicks never replay', async () => {
  const f = mount();
  f.send('frame', undefined, { frame: 'pixels' });
  await flush();
  f.send('motion', 7);
  f.send('click', 6, { tap: 1, count: 1 });
  f.send('click', 7, { ref: 'other', tap: 1, count: 1 });
  f.send('click', 7, { key: 'other', tap: 1, count: 1 });
  assert.equal(f.layers.size, 0);
  f.send('click', 7, { tap: 1, count: 1 });
  assert.equal(f.layers.size, 1);
  f.document.hidden = true;
  f.document.dispatchEvent(new Event('visibilitychange'));
  f.send('motion', 8);
  f.send('click', 8, { tap: 1, count: 1 });
  f.document.hidden = false;
  f.document.dispatchEvent(new Event('visibilitychange'));
  f.send('click', 8, { tap: 1, count: 1 });
  f.clock.reduced = true;
  f.send('motion', 9);
  f.send('click', 9, { tap: 1, count: 1 });
  f.clock.reduced = false;
  f.clock.now += 1000;
  f.send('motion', 10);
  f.send('click', 10, { tap: 1, count: 3 });
  f.send('click', 10, { tap: 2, count: 3 });
  f.send('click', 10, { tap: 3, count: 3 });
  assert.equal(f.layers.size, 0);
  f.send('motion', 11);
  f.send('click', 11, { tap: 1, count: 1, startedAt: f.clock.now });
  assert.equal(f.layers.size, 1);
  f.store.epoch++;
  assert.equal(f.layers.size, 0);
  f.unmount();
});
