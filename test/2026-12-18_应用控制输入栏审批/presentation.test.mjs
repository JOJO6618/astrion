import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import test from 'node:test';
import { runInNewContext } from 'node:vm';
import { compileTemplate, parse } from '@vue/compiler-sfc';
import ts from 'typescript';
import { createSSRApp } from 'vue';
import { renderToString } from 'vue/server-renderer';
import { createI18n } from 'vue-i18n';
import { actions } from '../../desktop-electron/src/computer-use/policy.js';

const require = createRequire(import.meta.url);
const source = (name) => readFileSync(new URL(`../../static/src/${name}`, import.meta.url), 'utf8');
function run(code, imports = {}, window = {}) {
  const { outputText } = ts.transpileModule(code, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  });
  const exports = {};
  runInNewContext(outputText, {
    exports,
    window,
    require: (name) => imports[name] ?? require(name)
  });
  return exports;
}
const settings = parse(source('components/settings/tabs/ComputerTab.vue')).descriptor;
const template = compileTemplate({
  source: settings.template.content,
  filename: 'ComputerTab.vue',
  id: 'computer',
  ssr: true,
  ssrCssVars: []
});
assert.deepEqual(template.errors, []);
const { ssrRender } = run(template.code);
const { grantSource } = run(
  'export ' + settings.scriptSetup.content.match(/function grantSource\b[\s\S]*?\n\}/)[0]
);

for (const locale of ['zh-CN', 'en-US']) {
  const computer = run(source(`locales/${locale}/computer.ts`)).default;
  const i18n = createI18n({ legacy: false, locale, messages: { [locale]: { computer } } });
  const t = (key, ...args) => (key.startsWith('computer.') ? i18n.global.t(key, ...args) : key);
  const deps = { '@/locales': { i18n, t } };
  test(`${locale}: all desktop actions have a short local summary, external text stays intact`, () => {
    const view = run(source('utils/chatDisplay.ts'), { ...deps, './icons': { TOOL_ICON_MAP: {} } });
    assert.deepEqual(Object.keys(computer.actions).sort(), [...actions].sort());
    for (const action of actions) {
      const tool = { name: 'computer_use', argumentSnapshot: { action } };
      for (const status of ['preparing', 'running', 'completed']) {
        const text = view.getToolStateText({ ...tool, status });
        assert.equal(text, computer.actions[action]);
        assert.doesNotMatch(text, /[·•⋅]/);
      }
    }
    const base = { name: 'computer_use', status: 'running' };
    assert.equal(view.getToolStateText(base), computer.title);
    assert.equal(view.getToolStateText({ ...base, arguments: { action: 'X·Y' } }), 'X·Y');
    assert.equal(view.getToolStatusText({ ...base, intent_full: 'A·B' }), 'A·B');
  });

  test(`${locale}: takeover errors are sentences and preserve the original error`, async () => {
    const reply = { success: false, taken: true, error: 'A·B' };
    const { computerRequest } = run(
      source('stores/computerUse.ts'),
      {
        ...deps,
        '@/app/methods/ui/viewVisibility': {}
      },
      { astrionComputer: { manage: async () => reply } }
    );
    await assert.rejects(computerRequest('takeover'), {
      message: locale === 'zh-CN' ? '已暂停智能体输入。A·B' : 'Agent input is paused. A·B'
    });
    reply.taken = false;
    await assert.rejects(computerRequest('return'), { message: 'A·B' });
  });

  test(`${locale}: render application names, ownership, display counts and permission labels`, async () => {
    const app = createSSRApp({
      ssrRender,
      setup: () => ({
        config: {
          scope: 'full',
          clickEffect: 'rays',
          grants: [
            { id: '1', name: 'One·Two', bundle: 'org.test.one', owner: '["WS·1","C1"]' },
            { id: '2', name: 'App', bundle: 'org.test.two', owner: '*' }
          ],
          detached: [0, 1, 2].map((count) => ({ name: `D${count}`, id: String(count), count }))
        },
        grantSource,
        scopes: [],
        clickEffects: [],
        error: '',
        active: true,
        operationError: '',
        loading: false,
        checkPermissions() {},
        load() {},
        saving: false,
        opening: false,
        checking: false,
        permissionError: '',
        permissionState: {},
        permissionLabel: () => '',
        permissions: [{ field: 'accessibility', kind: 'ax', title: 'computer.ax' }]
      })
    });
    app.config.globalProperties.$t = t;
    for (const component of ['UiSelect', 'UiSwitch', 'UiNotice', 'UiErrorIndicator'])
      app.component(component, { render: () => null });
    const html = await renderToString(app);
    assert(html.includes(computer.clickEffect) && html.includes(computer.clickEffectDesc));
    assert(html.includes('One·Two') && html.includes('WS·1 / C1'));
    assert(html.includes(computer.always) && html.includes(computer.session));
    assert(
      html.includes(`aria-label="${t('computer.grantPermission', { permission: computer.ax })}"`)
    );
    assert.doesNotMatch(html.replace('One·Two', '').replace('WS·1', ''), /[·•⋅]/);
    for (const count of [0, 1, 2]) {
      const expected =
        locale === 'zh-CN' ? `${count} 个应用窗口` : `${count} app window${count === 1 ? '' : 's'}`;
      assert(html.includes(expected), expected);
    }
  });
}
