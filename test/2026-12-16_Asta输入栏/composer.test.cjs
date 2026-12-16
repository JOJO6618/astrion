const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ts = require('typescript');
const vue = require('vue');
const { parse, compileScript } = require('@vue/compiler-sfc');
const { compile, locale } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');

function dragFixture() {
  const received = [];
  const asta = {
    snapshot: { settings: { enabled: true } },
    attachFiles: (files) => received.push(...files)
  };
  const body = new EventTarget();
  body.getBoundingClientRect = () => ({ left: 0, top: 0, right: 800, bottom: 600 });
  const { dragMethods } = compile(
    'static/src/app/methods/upload/drag.ts',
    {
      '@/locales': locale,
      '../../../stores/asta': { useAstaStore: () => asta },
      '../../../stores/model': {},
      '../../../stores/policy': { usePolicyStore: () => ({}) },
      './shared': {}
    },
    { document: { body } }
  );
  const host = { ...dragMethods, astaRoute: 'asta', dragOverActive: false, isConnected: false };
  host.setupDragAndDrop();
  function dispatch(name, files = [], types = ['Files'], clientX = 200) {
    const event = Object.assign(new Event(name, { cancelable: true }), {
      dataTransfer: { files, types },
      clientX,
      clientY: 120
    });
    body.dispatchEvent(event);
    return event.defaultPrevented;
  }
  return { host, asta, dispatch, received };
}

test('Asta shows the shared overlay for files only and attaches a mixed drop once', () => {
  const { host, dispatch, received } = dragFixture();
  dispatch('dragenter', [], ['text/plain']);
  assert.equal(host.dragOverActive, false);
  dispatch('dragenter');
  assert.equal(host.dragOverActive, true);
  dispatch('dragleave'); // crossed a child boundary
  assert.equal(host.dragOverActive, true);
  dispatch('dragleave', [], ['Files'], 0);
  assert.equal(host.dragOverActive, false);
  dispatch('dragenter');
  assert.ok(dispatch('dragover'));
  const files = [{ name: 'note.txt' }, { name: 'image.png' }, { name: 'movie.mp4' }];
  assert.ok(dispatch('drop', files));
  assert.equal(host.dragOverActive, false);
  assert.deepEqual(received, files);
  host.teardownDragAndDrop();
  assert.equal(dispatch('dragenter'), false);
  assert.equal(dispatch('drop', files), false);
  assert.deepEqual(received, files);
});

test('Asta declines disabled or busy drops, normal chat still dispatches its own files', () => {
  const { host, asta, dispatch, received } = dragFixture();
  const files = [{ name: 'note.txt' }];
  for (const [target, key, blocked] of [
    [asta, 'uploading', true],
    [asta, 'resetBusy', true],
    [asta.snapshot.settings, 'enabled', false]
  ]) {
    target[key] = blocked;
    dispatch('dragenter');
    assert.equal(host.dragOverActive, false);
    dispatch('drop', files);
    target[key] = !blocked;
  }
  host.astaRoute = '';
  host.isConnected = true;
  const normal = [];
  host.processDroppedFiles = (rows) => normal.push(...rows);
  dispatch('dragenter');
  assert.equal(host.dragOverActive, true);
  dispatch('drop', files);
  assert.deepEqual(normal, files);
  assert.deepEqual(received, []);
});

test('popover tracks composer bounds independently of button width and ordinary auto-placement', () => {
  const file = path.resolve(__dirname, '../../static/src/components/ui/UiPopover.vue');
  const script = compileScript(parse(fs.readFileSync(file, 'utf8')).descriptor, { id: 'popover' });
  const { outputText } = ts.transpileModule(script.content, {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS }
  });
  const mod = { exports: {} };
  let resized, observing;
  class ResizeObserver {
    constructor(callback) {
      resized = callback;
    }
    observe(element) {
      observing = element;
    }
    disconnect() {
      observing = null;
    }
  }
  const window = Object.assign(new EventTarget(), { innerWidth: 1100, innerHeight: 800 });
  vm.runInNewContext(outputText, {
    module: mod,
    exports: mod.exports,
    window,
    document: new EventTarget(),
    ResizeObserver,
    require: (id) => {
      assert.equal(id, 'vue');
      return { ...vue, onBeforeUnmount() {} };
    }
  });
  const button = { left: 151, top: 660, bottom: 692, width: 32 };
  const composer = { left: 140, top: 620, bottom: 703, width: 820 };
  const props = {
    open: true,
    minWidth: 224,
    maxHeight: 320,
    anchor: { getBoundingClientRect: () => button },
    above: { getBoundingClientRect: () => composer }
  };
  const panel = { offsetHeight: 76, style: { setProperty() {} }, querySelector: () => null };
  const scope = vue.effectScope();
  const ui = scope.run(() => mod.exports.default.setup(props, { expose() {}, emit() {} }));
  ui.onEnter(panel);
  assert.equal(observing, props.above);
  assert.equal(panel.style.left, '140px');
  assert.equal(panel.style.top, '536px');
  assert.equal(panel.style.width, '224px');
  assert.equal(panel.style.transformOrigin, '27px bottom');
  composer.top -= 80;
  resized();
  assert.equal(panel.style.top, '456px');
  ui.detach();
  assert.equal(observing, null);
  props.above = null;
  ui.place(panel);
  assert.equal(panel.style.left, '151px');
  assert.equal(panel.style.top, '697px');
  scope.stop();
});
