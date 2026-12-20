import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { setImmediate as settle } from 'node:timers/promises';
import { parse } from '@vue/compiler-sfc';
import ts from 'typescript';
import * as vue from 'vue';

const source = (path) => readFileSync(new URL(`../../static/src/${path}`, import.meta.url), 'utf8');
function execute(code, globals) {
  const { outputText } = ts.transpileModule(code, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  });
  const exports = {};
  runInNewContext(outputText, { exports, ...globals });
  return exports;
}

test('reusing the settings view reloads grants without needing a window focus or document event', async () => {
  const window = new EventTarget();
  const document = new EventTarget();
  document.hidden = false;
  let show, mount, dispose;
  window.astrionShell = {
    onVisibility: (callback) => {
      show = callback;
    }
  };
  const visibility = execute(source('app/methods/ui/viewVisibility.ts'), { window });
  const props = vue.reactive({ active: true });
  const calls = [];
  let grants = [];
  const imports = {
    vue: {
      ...vue,
      onMounted: (fn) => {
        mount = fn;
      },
      onBeforeUnmount: (fn) => {
        dispose = fn;
      }
    },
    '@/utils/desktopPlatform': { isWindowsDesktopShell: () => false },
    '@/app/methods/ui/viewVisibility': visibility,
    '@/components/computer-use/computer.scss': {},
    '@/stores/computerUse': {
      async computerRequest(op) {
        calls.push(op);
        return op === 'settings' ? { grants } : {};
      }
    },
    '@/utils/saveQueue': { createSaveQueue: () => ({ cancel() {} }) },
    '@/locales': { t: (key) => key }
  };
  const { descriptor } = parse(source('components/settings/tabs/ComputerTab.vue'));
  const { config } = execute(`${descriptor.scriptSetup.content}\nexport { config };`, {
    window,
    document,
    defineProps: () => props,
    require(name) {
      if (!(name in imports)) throw Error(`Unexpected import ${name}`);
      return imports[name];
    }
  });
  mount();
  await settle();
  assert.deepEqual(calls, ['settings', 'permissions']);
  show({ visible: false });
  grants = [{ id: 'asta', owner: '*' }];
  window.dispatchEvent(new Event('focus'));
  assert.equal(config.value.grants.length, 0);
  assert.equal(calls.length, 2);
  show({ visible: true });
  await settle();
  assert.equal(config.value.grants[0].id, 'asta');
  assert.deepEqual(calls, ['settings', 'permissions', 'settings']);
  props.active = false;
  await vue.nextTick();
  show({ visible: false });
  show({ visible: true });
  assert.equal(calls.length, 3);
  props.active = true;
  await settle();
  assert.deepEqual(calls.slice(3), ['settings', 'permissions']);
  dispose();
  show({ visible: false });
  show({ visible: true });
  assert.equal(calls.length, 5);
});
