const test = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { resolve } = require('node:path');
const { build } = require('esbuild');
const { parse, compileScript } = require('@vue/compiler-sfc');
const { createSSRApp } = require('vue');
const { renderToString } = require('@vue/server-renderer');

// Compile the actual Vue setup scripts with the two real locale bundles, without a browser.
async function component(path, locale) {
  const root = resolve(__dirname, '../../static/src');
  const filename = resolve(root, 'components/settings/tabs', path);
  const { descriptor } = parse(readFileSync(filename, 'utf8'), { filename });
  const script = compileScript(descriptor, { id: 'stats', inlineTemplate: true });
  const result = await build({
    stdin: { contents: script.content, resolveDir: resolve(filename, '..'), loader: 'ts' },
    bundle: true, write: false, format: 'cjs', platform: 'node', external: ['vue'],
    plugins: [{
      name: 'stats-i18n',
      setup(builder) {
        builder.onResolve({ filter: /^@\/locales$/ }, () => ({ path: locale, namespace: 'locale' }));
        builder.onLoad({ filter: /.*/, namespace: 'locale' }, () => ({
          resolveDir: resolve(root, 'locales', locale),
          contents: `import usageStats from './usageStats'; import storageStats from './storageStats';
            export const currentLocale = { value: '${locale}' };
            export function t(key) { const [ns, field] = key.split('.'); return { usageStats, storageStats }[ns][field]; }`
        }));
      }
    }]
  });
  const output = { exports: {} };
  new Function('module', 'require', result.outputFiles[0].text)(output, require);
  return output.exports.default;
}

for (const locale of ['zh-CN', 'en-US']) {
  test(`${locale} keeps small assistants visible in both usage breakdowns and storage`, async () => {
    const usage = await component('usage/UsageComposition.vue', locale);
    const storage = await component('storage/StorageLegend.vue', locale);
    const sources = ['ws:a', 'ws:b', 'ws:c', 'ws:d', 'ws:e', 'asta', 'dream'].map((id, i) => ({
      id, label: '', tokens: [50, 20, 10, 9, 8, 2, 1][i]
    }));
    const breakdown = {
      kinds: { main: 60, sub_agent: 20, thinking_summary: 10, review_agent: 7, asta: 2, dream: 1 },
      modes: { agent: 100 }, sources
    };
    const html = await renderToString(createSSRApp(usage, { sources, breakdown, showSources: true }));
    const categories = [{ id: 'asta', bytes: 1024 }, { id: 'dream', bytes: 3072 }];
    const disk = await renderToString(createSSRApp(storage, { categories, total: 4096 }));
    for (const name of ['Asta', 'Dream']) {
      assert.equal(html.split(`>${name}<`).length - 1, 2);
      assert.ok(disk.includes(`>${name}<`));
      for (const rendered of [html, disk]) assert.ok(rendered.includes(`var(--stats-${name.toLowerCase()})`));
    }
    assert.match(html, /17%/);
    assert.match(disk, /25(?:\.0)?%/);
    assert.match(disk, /75(?:\.0)?%/);
  });
}
