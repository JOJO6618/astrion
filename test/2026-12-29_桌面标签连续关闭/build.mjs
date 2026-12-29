// Run from the repository root with node test/2026-12-29_桌面标签连续关闭/build.mjs,
// then open output/index.html in Chromium. No Host, storage or real conversations.
import { build } from 'vite';
import vue from '@vitejs/plugin-vue';
import { copyFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

const local = (path) => fileURLToPath(new URL(path, import.meta.url));
await build({
  configFile: false,
  root: local('.'),
  plugins: [vue()],
  define: { 'process.env.NODE_ENV': JSON.stringify('production') },
  resolve: {
    alias: [{ find: /^@\/(stores\/(asta|conversationTabs)|utils\/(icons|desktopPlatform)|locales)$/, replacement: local('fixture.js') }]
  },
  build: {
    outDir: 'output',
    emptyOutDir: false,
    lib: { entry: local('checks.js'), name: 'TabChecks', formats: ['iife'], fileName: () => 'checks.js' }
  }
});
await copyFile(local('index.html'), local('output/index.html'));
