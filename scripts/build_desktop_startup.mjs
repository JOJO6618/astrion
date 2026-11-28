import { copyFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';

const source = new URL('../static/src/desktop-startup/', import.meta.url);
const output = new URL('../static/dist/startup/', import.meta.url);

// The packaged shell loads this page from disk before its loopback server exists.
// A classic script keeps file URL loading independent of the module loader.
await build({
  configFile: false,
  logLevel: 'warn',
  css: { preprocessorOptions: { scss: { silenceDeprecations: ['legacy-js-api'] } } },
  build: {
    outDir: fileURLToPath(output),
    emptyOutDir: true,
    lib: {
      entry: fileURLToPath(new URL('main.ts', source)),
      name: 'AstrionStartup',
      formats: ['iife'],
      fileName: () => 'app.js'
    },
    rollupOptions: { output: { assetFileNames: 'style[extname]' } }
  }
});
await copyFile(new URL('index.html', source), new URL('index.html', output));
