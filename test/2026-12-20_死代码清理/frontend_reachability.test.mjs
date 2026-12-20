import assert from 'node:assert/strict';
import { readdir } from 'node:fs/promises';
import { join, relative, sep } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';

const root = fileURLToPath(new URL('../../', import.meta.url));
const source = join(root, 'static/src');

// Only report SFCs. TS workers, type-only files and separately built startup assets
// have their own entry points, so absence from this graph is inconclusive for them.
test('check Vue components against the real Vite entry graph, including lazy imports', async () => {
  const loaded = new Set();
  await build({
    root,
    logLevel: 'error',
    build: { write: false },
    plugins: [{
      name: 'audit-vue-entries',
      generateBundle() {
        for (const id of this.getModuleIds()) {
          const file = id.split('?')[0];
          if (file.endsWith('.vue')) loaded.add(relative(source, file).split(sep).join('/'));
        }
      }
    }]
  });
  const components = (await readdir(source, { recursive: true }))
    .filter(file => file.endsWith('.vue'))
    .map(file => file.split(sep).join('/'));
  assert.ok(components.length && loaded.size);
  assert.deepEqual(components.filter(name => !loaded.has(name)).sort(), [],
    'Review missing component entry points, runtime loading and test fixtures before removing files');
});
