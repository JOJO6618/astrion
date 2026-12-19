import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { setImmediate as flush } from 'node:timers/promises';
import { runInNewContext } from 'node:vm';
import { compileScript, parse } from '@vue/compiler-sfc';
import ts from 'typescript';
import * as vue from 'vue';

const source = (file) => readFileSync(new URL(`../../static/src/${file}`, import.meta.url), 'utf8');
const { descriptor } = parse(source('components/settings/tabs/SandboxDataAccess.vue'));
const script = compileScript(descriptor, { id: 'dataAccess', inlineTemplate: true });
function execute(code, modules = {}, globals = {}) {
  const { outputText } = ts.transpileModule(code, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  });
  const exports = {};
  runInNewContext(outputText, { exports, require: (key) => modules[key], ...globals });
  return exports.default;
}

function mount(locale = 'zh-CN') {
  const labels = execute(source(`locales/${locale}/sandbox.ts`));
  const t = (key) => labels[key.split('.')[1]] ?? key;
  const requests = [];
  const document = new EventTarget();
  let visible, unmount;
  const component = execute(
    script.content,
    {
      vue: {
        ...vue,
        onMounted: (fn) => fn(),
        onBeforeUnmount: (fn) => {
          unmount = fn;
        }
      },
      '@/components/ui/UiSwitch.vue': { default: { name: 'UiSwitch' } },
      '@/components/ui/UiErrorIndicator.vue': { default: { name: 'UiErrorIndicator' } },
      '@/app/methods/ui/viewVisibility': {
        onViewVisibilityChange(callback) {
          visible = callback;
          return () => {
            visible = undefined;
          };
        }
      }
    },
    {
      document,
      fetch(url, init) {
        return new Promise((resolve, reject) =>
          requests.push({
            url,
            init,
            reject,
            respond: (saved, effective, ok = true) =>
              resolve({ ok, json: async () => ({ success: true, saved, effective }) })
          })
        );
      }
    }
  );
  const render = component.setup({}, { expose() {} });
  const view = () => {
    const [copy, toggle] = render({ $t: t }, []).children;
    assert.equal(copy.children.length, 2);
    const title = copy.children[0].children;
    const indicator = title.find((v) => v.type?.name === 'UiErrorIndicator').props;
    return {
      toggle: toggle?.props,
      retry: indicator.retry,
      busy: indicator.busy,
      status: title.find((v) => v.props?.role === 'status')?.children,
      error: indicator.message
    };
  };
  return { view, requests, document, show: () => visible?.(true), unmount, labels };
}

for (const [locale, label] of [
  ['zh-CN', '允许智能体访问 Astrion 数据目录'],
  ['en-US', 'Allow agents to access the Astrion data directory']
]) {
  test(`${locale} renders saved value, shows restart only for a pending change and allows reverting`, async () => {
    const { view, requests, labels } = mount(locale);
    assert.equal(requests[0].url, '/api/sandbox/data-access');
    assert.equal(requests[0].init.cache, 'no-store');
    requests[0].respond(false, false);
    await flush();
    assert.equal(view().toggle.label, label);
    assert.equal(view().toggle.checked, false);
    assert.equal(view().status, undefined);
    for (const next of [true, false]) {
      const count = requests.length;
      view().toggle.onToggle();
      assert.equal(view().toggle.disabled, true);
      view().toggle.onToggle();
      assert.equal(requests.length, count + 1);
      const req = requests.at(-1);
      assert.equal(req.init.method, 'POST');
      assert.deepEqual(JSON.parse(req.init.body), { allowed: next });
      req.respond(next, false);
      await flush();
      assert.equal(view().toggle.checked, next);
      assert.equal(view().status, next ? labels.dataRestart : undefined);
    }
  });
}

test('failed or malformed replies cannot invent success, and retry works', async () => {
  const { view, requests, labels } = mount();
  requests[0].reject(new Error('offline'));
  await flush();
  assert.match(view().error, /offline/);
  view().retry();
  assert.equal(view().busy, true);
  assert.match(view().error, /offline/);
  requests[1].respond(true, true);
  await flush();
  assert.equal(view().error, '');
  for (const reply of [
    [false, true, false],
    ['false', true]
  ]) {
    view().toggle.onToggle();
    requests.at(-1).respond(...reply);
    await flush();
    assert.equal(view().error, labels.dataAccessFailed);
    assert.equal(view().toggle.checked, true);
    assert.equal(view().toggle.disabled, false);
    assert.equal(view().status, undefined);
  }
});

test('refresh ignores stale reads, in-flight writes and late responses after unmount', async () => {
  const { view, requests, show, document, unmount, labels } = mount();
  show();
  requests[1].respond(true, true);
  await flush();
  requests[0].respond(false, false);
  await flush();
  assert.equal(view().toggle.checked, true);
  view().toggle.onToggle();
  show();
  assert.equal(requests.length, 3);
  requests[2].respond(false, true);
  await flush();
  assert.equal(view().status, labels.dataRestart);
  document.dispatchEvent(new Event('visibilitychange'));
  unmount();
  requests[3].respond(true, true);
  show();
  document.dispatchEvent(new Event('visibilitychange'));
  await flush();
  assert.equal(requests.length, 4);
  assert.equal(view().toggle.checked, false);
});
