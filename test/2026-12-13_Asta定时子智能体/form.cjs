const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const ts = require('typescript');
const vue = require('vue');
const { parse, compileScript } = require('@vue/compiler-sfc');

const root = path.resolve(__dirname, '../../static/src/components/schedules');
function load(source) {
  const { outputText } = ts.transpileModule(source, {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS }
  });
  const imports = {
    vue: { ...vue, onMounted: () => {} },
    '@/locales': { t: (key) => key },
    '@/stores/model': { useModelStore: () => ({}) }
  };
  const api = {};
  new Function('exports', 'require', outputText)(api, (key) => imports[key] ?? {});
  return api;
}

test('Asta schedule editor saves the child policy only for child plans', () => {
  const { newDefinition, scheduleInput } = load(fs.readFileSync(path.join(root, 'useSchedules.ts'), 'utf8'));
  const { descriptor } = parse(fs.readFileSync(path.join(root, 'ScheduleSettings.vue'), 'utf8'));
  const component = load(compileScript(descriptor, { id: 'schedule-settings' }).content).default;
  const draft = vue.reactive(newDefinition('Morning', 'default', 'asta'));
  const editor = component.setup({ definition: draft, edit: (mutate) => mutate(draft) }, { expose() {}, emit() {} });
  assert.equal(editor.subAgent.value, undefined);
  editor.setExecutor('sub_agent');
  assert.equal(scheduleInput(draft).sub_agent.reuse_policy, 'reuse');
  editor.setChildWorkspace('default');
  editor.setReusePolicy('new');
  editor.setReusePolicy('invalid');
  assert.equal(scheduleInput(draft).sub_agent.reuse_policy, 'new');
  assert.equal(scheduleInput(draft).sub_agent.workspace_id, 'default');
  editor.setExecutor('asta');
  assert.equal(editor.subAgent.value, undefined);
  assert.equal('sub_agent' in scheduleInput(draft), false);
  assert.equal('sub_agent' in scheduleInput(newDefinition('Project', 'default')), false);
});
