import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import ts from 'typescript';

function load(file, mocks) {
  const src = fs.readFileSync(new URL('../../static/src/' + file, import.meta.url), 'utf8');
  const { outputText } = ts.transpileModule(src, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  });
  const exports = {};
  new Function('exports', 'require', outputText)(exports, (name) => mocks[name] ?? {});
  return exports;
}
const locale = { t: (key, fields) => `${key} ${fields?.status ?? ''}` };
const { remoteFetch, responseJson } = load('utils/remoteResponse.ts', { '@/locales': locale });
const origin = 'https://relay.invalid';
const part = 4 * 1024 * 1024;
const key = '11223344-5566-7788-9900-aabbccddeeff';
const path = `/api/remote-response/${key}/`;
const url = '/api/conversations/conv_test/bootstrap';
const manifest = (size) =>
  Response.json(
    { key, size, part, mime: 'application/json' },
    {
      headers: { 'content-type': 'application/vnd.astrion.parts+json' }
    }
  );
const packet = (body) =>
  new Response(body, { headers: { 'content-type': 'application/octet-stream' } });

test('one request and five chunks preserve split UTF-8, scope and signal', async () => {
  const source = { text: '测试'.repeat(3_000_000) };
  const bytes = new TextEncoder().encode(JSON.stringify(source));
  const { signal } = new AbortController();
  let calls = 0;
  const request = remoteFetch(async (target, init) => {
    assert.equal(init.signal, signal);
    if (calls++ === 0) {
      assert.equal(target, url);
      assert.equal(init.headers.get('x-requested-with'), 'Astrion-Parts-1');
      assert.equal(init.headers.get('x-astrion-workspace-id'), 'workspace');
      return manifest(bytes.length);
    }
    const start = part * (calls - 2);
    assert.equal(target, path + start);
    return packet(bytes.slice(start, start + part));
  }, origin);
  const reply = await request(url, { signal, headers: { 'x-astrion-workspace-id': 'workspace' } });
  assert.ok((await responseJson(reply)).text === source.text);
  assert.equal(calls, 6);
});

test('abort, truncation and expiry cancel the pending transfer', async () => {
  for (const scenario of ['abort', 'truncated', 'expired']) {
    const controller = new AbortController();
    const requests = [];
    const request = remoteFetch(async (target) => {
      requests.push(target);
      if (target === url) return manifest(part + 1);
      if (target === path + 'cancel') return packet('');
      if (scenario === 'expired') return Response.json({ error: 'expired' }, { status: 410 });
      if (scenario === 'abort') controller.abort();
      return packet(new Uint8Array(scenario === 'abort' ? part : 12));
    }, origin);
    const error = { abort: /AbortError/, truncated: /invalidRemotePart/, expired: /expired/ }[
      scenario
    ];
    await assert.rejects(request(url, { signal: controller.signal }), error);
    assert.deepEqual(requests, [url, path + '0', path + 'cancel']);
  }
});

test('invalid JSON reports HTTP status, normal error details and other transports survive', async () => {
  await assert.rejects(responseJson(new Response('', { status: 502 })), /invalidResponse 502/);
  const request = remoteFetch(async (_, init) => {
    assert.ok(!init?.headers);
    return Response.json({ error: 'ok' }, { status: 413 });
  }, origin);
  assert.equal((await responseJson(await request(url, { method: 'POST' }))).error, 'ok');
  assert.equal((await request('https://other.invalid/api/status')).status, 413);
  await assert.rejects(
    remoteFetch(async () => manifest(257 * 1024 * 1024), origin)(url),
    /invalidRemotePart/
  );
});

test('collapsed MCP tools have no image elements, expanded ones use scoped links', () => {
  const { renderEnhancedToolResult } = load('components/chat/actions/toolRenderers.ts', {
    '@/locales': locale,
    '@/app/methods/workspaceRequestScope': {
      withWorkspaceScope: (url) => url + (url.includes('?') ? '&' : '?') + 'workspace_id=w'
    },
    './subAgentResults': { renderSubAgentResult: () => null },
    './toolResultHtml': new Proxy(
      { body: (s) => s, escapeHtml: (s) => s },
      { get: (obj, k) => obj[k] ?? (() => '') }
    )
  });
  const html = (result, open) =>
    renderEnhancedToolResult({ tool: { name: 'mcp__test__look', result } }, null, null, null, open);
  const legacy = {
    legacy_images: { conversation: 'conv_test', seq: 2, call: 'a&b', indices: [1] }
  };
  assert.doesNotMatch(html(legacy, false), /<img/);
  assert.match(html(legacy, true), /mcp-images\/2\/1\?call=a%26b&workspace_id=w/);
  const stored = { media_refs: [{ kind: 'image', media_id: 'sha256:' + 'f'.repeat(64) }] };
  assert.match(html(stored, true), /media\/sha256%3A[f]{64}\?workspace_id=w/);
});
