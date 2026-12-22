import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { compileScript, parse } from '@vue/compiler-sfc';
import { build } from 'esbuild';

const filename = 'static/src/components/settings/tabs/VoiceTab.vue';
const { descriptor } = parse(readFileSync(filename, 'utf8'), { filename });
const result = await build({
  stdin: { contents: compileScript(descriptor, { id: 'voice-test' }).content +
    '\nexport { createRenderer, nextTick } from "vue";', loader: 'ts', resolveDir: process.cwd() },
  bundle: true, platform: 'node', format: 'esm', write: false,
  plugins: [{ name: 'voice-settings', setup(builder) {
    builder.onResolve({ filter: /^@\/locales$|\.vue$/ }, ({ path }) => ({ path, namespace: 'stub' }));
    builder.onLoad({ filter: /.*/, namespace: 'stub' }, () => ({
      contents: 'export const t = key => key, currentLocale = {value:"en-US"}; export default {}'
    }));
  } }]
});
globalThis.window = new EventTarget();
const { default: component, createRenderer, nextTick } = await import('data:text/javascript;base64,' +
  Buffer.from(result.outputFiles[0].text).toString('base64'));

test('settings query never requests access and each macOS status offers only its own action', async t => {
  const calls = [];
  const info = { speech: 0, microphone: 0, declared: true, preferences: { shortcut: 'Fn' } };
  globalThis.window = Object.assign(new EventTarget(), { astrionSpeech: {
    listen: () => () => {},
    async request(type, service) {
      calls.push([type, service]);
      if (type === 'info') return { ...info };
      if (type === 'authorize') info[service] = service === 'microphone' ? 2 : 1;
      return {};
    }
  } });
  const noop = () => {};
  const renderer = createRenderer({ createComment: () => ({}), insert: noop, remove: noop,
    parentNode: () => null, nextSibling: () => null });
  const app = renderer.createApp({ ...component, render: () => null });
  const state = app.mount({}).$.setupState;
  t.after(() => { app.unmount(); delete globalThis.window; });
  await nextTick();
  assert.deepEqual(calls, [['info', undefined]]);
  const actions = () => state.permissions.map(item => item.action);
  assert.deepEqual(actions(), ['authorize', 'authorize']);
  await state.authorize('microphone');
  assert.deepEqual(actions(), ['authorize', 'openPrivacy']);
  await state.authorize('speech');
  assert.deepEqual(actions(), ['openPrivacy', 'openPrivacy']);
  await state.authorize('microphone');
  assert.deepEqual(calls.filter(([type]) => type !== 'info'), [
    ['authorize', 'microphone'], ['authorize', 'speech'], ['privacy', 'microphone']
  ]);
  for (const [speech, microphone, stateName] of [[2, 1, 'restricted'], [3, 3, 'allowed']]) {
    Object.assign(info, { speech, microphone });
    window.dispatchEvent(new Event('focus'));
    await nextTick();
    assert.deepEqual(actions(), [null, null]);
    assert.ok(state.permissions.every(item => item.state === `speech.${stateName}`));
  }
});
