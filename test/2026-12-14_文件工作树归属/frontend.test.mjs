import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createRequire } from 'node:module';
import ts from 'typescript';

const result = await build({
  stdin: {
    contents: `export * from '@/utils/fileOrigin';
    export * from '@/utils/responseBlocks';
    export * from '@/app/methods/workspaceRequestScope';
    export * from '@/components/chat/citationChips';
    export * from '@/composables/useMarkdownRenderer';`,
    resolveDir: process.cwd()
  },
  alias: { '@': resolve('static/src') },
  bundle: true,
  platform: 'node',
  format: 'cjs',
  write: false,
  plugins: [
    {
      name: 'unrelated-ui',
      setup(b) {
        b.onResolve({ filter: /^(@\/locales|\.\/citationFavicon)$/ }, (args) => ({
          path: args.path,
          namespace: 'ui'
        }));
        b.onLoad({ filter: /.*/, namespace: 'ui' }, () => ({
          contents: `export const t = x => x, faviconFallbackHtml = () => '', upgradeCitationFavicons = () => {};`
        }));
      }
    }
  ]
});
const mod = { exports: {} };
new Function('module', 'exports', 'require', result.outputFiles[0].text)(
  mod,
  mod.exports,
  createRequire(import.meta.url)
);
const api = mod.exports;
const origin = (name) =>
  '@worktree/r' + Buffer.from('.astrion/worktrees/' + name).toString('base64url');
const a = origin('目录 A'),
  b = origin('B');

test('durable and streaming blocks retain distinct file origins', () => {
  const message = { actions: [] };
  for (const [id, root] of [
    ['1', a],
    ['2', b]
  ]) {
    const data = { block_id: id, response_message_id: id, file_origin: root };
    api.applyResponseBlock(message, data, 'text', 'start');
    api.applyResponseBlock(message, { ...data, content: 'text' }, 'text', 'chunk');
    api.applyResponseBlock(message, data, 'text', 'end');
    assert.equal(message.actions.at(-1).fileOrigin, root);
    assert.equal(
      api.responseBlockActions({ display_blocks: [{ id, file_origin: root }] })[0].fileOrigin,
      root
    );
  }
  assert.equal(api.fileReference('output/a.txt', a), `${a}/output/a.txt`);
  assert.equal(api.fileReference('output/a.txt'), 'output/a.txt');
  for (const p of [
    '/workspace/a',
    '/Users/a',
    'C:/a',
    '.astrion/user_upload/x',
    '.astrion/worktrees/B/x',
    'https://example.org/image'
  ])
    assert.equal(api.fileReference(p, a), p);
  assert.equal(api.displayFilePath(`${a}/src/a.ts`), '.astrion/worktrees/目录 A/src/a.ts');
});

test('same-path file citations retain their own snippet, image URL and preview after finalization', async () => {
  const token = 'src_example.ts#L2-3';
  const html = api.renderMarkdownText(`【file:${token},photo.png】【cite:src_web】`, false, true);
  assert.match(html, /data-citation-kind="file"/);
  assert.match(html, /data-citation-kind="cite"/);
  const source = readFileSync('static/src/components/chat/CitationCard.vue', 'utf8');
  const functions = ['isFile', 'isImageFile', 'fileContentUrl', 'openFile', 'maybeFetchSnippet']
    .map((name) => {
      const start = source.indexOf(`function ${name}(`);
      assert.ok(start >= 0);
      return (
        (name === 'maybeFetchSnippet' ? 'async ' : '') +
        source.slice(start, source.indexOf('\n}', start) + 2)
      );
    })
    .join('\n');
  const js = ts.transpileModule(functions, {
    compilerOptions: { target: ts.ScriptTarget.ES2022 }
  }).outputText;
  const cache = { value: {} },
    opened = [],
    current = {};
  const card = new Function(
    'fileRequestUrl',
    'snippetCache',
    'pendingSnippets',
    'current',
    'canPreviewFile',
    'quickDock',
    'closeCitationPopover',
    'fetch',
    'IMAGE_EXTS',
    js + '\nreturn {openFile,maybeFetchSnippet,fileContentUrl}'
  );
  const methods = card(
    api.fileRequestUrl,
    cache,
    new Set(),
    current,
    { value: true },
    { openPreview: (p) => opened.push(p) },
    () => {},
    async (url) => {
      const path = new URL(url, 'http://localhost').searchParams.get('path');
      return new Response(`zero\n${path}\nend\nignored`);
    },
    new Set(['.png'])
  );
  for (const root of [a, b]) {
    const chip = {
      dataset: { citationIds: `${token},photo.png`, citationKind: 'file' },
      classList: { add() {}, remove() {} },
      addEventListener() {},
      closest: () => ({ dataset: { fileOrigin: root } })
    };
    for (const final of [false, true])
      api.enhanceCitationChips({ querySelectorAll: () => [chip] }, [], { final });
    const [ann, image] = chip._citationAnnotations;
    current.value = ann;
    methods.openFile();
    await methods.maybeFetchSnippet(ann);
    assert.equal(cache.value[ann.id], `${root}/src_example.ts\nend`);
    assert.equal(
      new URL(methods.fileContentUrl(image), 'http://localhost').searchParams.get('path'),
      `${root}/photo.png`
    );
  }
  assert.equal(Object.keys(cache.value).length, 2);
  assert.deepEqual(opened, [`${a}/src_example.ts`, `${b}/src_example.ts`]);
});

test('clicking old Markdown links uses the original block after a switch', () => {
  const source = readFileSync('static/src/app/bootstrap.ts', 'utf8');
  const start = source.indexOf('function bindDownloadLinks(');
  const js = ts.transpileModule(source.slice(start, source.indexOf('\n}', start) + 2), {
    compilerOptions: { target: ts.ScriptTarget.ES2022 }
  }).outputText;
  const requests = [];
  const host = {
    currentConversationId: 'conv_fixture',
    currentHostWorkspaceId: 'ws',
    directory: a
  };
  api.bindWorkspaceRequestHost(host);
  const bind = new Function(
    'nodeFileReference',
    'isAbsoluteHostFilePath',
    'useConversationStore',
    'allowWorkspaceContent',
    'openWorkspaceFileResult',
    js + '\nreturn bindDownloadLinks'
  )(
    api.nodeFileReference,
    (p) => p.startsWith('/'),
    () => host,
    true,
    async (path, conversation) => {
      requests.push([path, conversation]);
      return { ok: true };
    }
  );
  const listeners = [];
  const links = [a, b, undefined, '@worktree/xZXh0'].map((fileOrigin) => ({
    setAttribute() {},
    getAttribute: () => 'same.md',
    closest: () => ({ dataset: { fileOrigin } }),
    addEventListener: (_, listener) => listeners.push(listener)
  }));
  bind({ querySelectorAll: () => links });
  for (const directory of [b, 'main']) {
    host.directory = directory;
    listeners.forEach((click) => click({ stopPropagation() {}, preventDefault() {} }));
    assert.deepEqual(requests.splice(0), [
      [`${a}/same.md`, undefined],
      [`${b}/same.md`, undefined],
      ['same.md', undefined],
      ['@worktree/xZXh0/same.md', 'conv_fixture']
    ]);
  }
  const query = new URL(
    api.fileRequestUrl('/api/file/content', '@worktree/xZXh0/same.md'),
    'http://localhost'
  ).searchParams;
  assert.equal(query.get('conversation_id'), 'conv_fixture');
  assert.equal(query.get('workspace_id'), 'ws');
});
