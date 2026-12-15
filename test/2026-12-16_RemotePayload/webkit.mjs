// Offline WebKit smoke test using the actual opaque-origin frame and CSRF wrapper.
import { webkit } from 'playwright';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import ts from 'typescript';

const read = (path) => readFileSync(new URL('../../' + path, import.meta.url), 'utf8');
const bridge = read('backend-rust/remote-relay/site/frame.js');
const security = read('static/security.js');
const { outputText } = ts.transpileModule(read('static/src/utils/remoteResponse.ts'), {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
});
const app = `
const exports = {}, require = () => ({ t: (key) => key });
${outputText}
window.fetch = exports.remoteFetch(window.fetch.bind(window), new URL(window.__ASTRION_REMOTE_NAVIGATION__.href).origin);
fetch('/api/conversations/conv_test/bootstrap').then(r => exports.responseJson(r))
  .then(v => parent.postMessage({ done: v.text === '测试'.repeat(3000000) ? 'exact' : 'mismatch' }, '*'))
  .catch(e => parent.postMessage({ done: e.message }, '*'));`;
const scripts = new Map([
  ['/assets/frame.js', bridge],
  ['/d/static/security.js', security],
  ['/d/static/app.js', app]
]);
const browser = await webkit.launch({ timeout: 10000 });
try {
  const page = await browser.newPage();
  page.on('pageerror', (err) => console.error(err.stack || err.message));
  page.on('console', (msg) => {
    if (msg.type() === 'error') console.error(msg.text(), msg.location());
  });
  await page.route('**/*', (route) => {
    const path = new URL(route.request().url()).pathname;
    if (scripts.has(path))
      return route.fulfill({
        contentType: 'text/javascript; charset=utf-8',
        headers: { 'Access-Control-Allow-Origin': '*' },
        body: Buffer.from(scripts.get(path))
      });
    const body =
      path === '/frame' ? read('backend-rust/remote-relay/site/frame.html') : '<main>test</main>';
    return route.fulfill({ contentType: 'text/html; charset=utf-8', body: Buffer.from(body) });
  });
  await page.goto('https://relay.invalid/');
  const result = await page.evaluate(
    () =>
      new Promise((resolve) => {
        const key = '11223344-5566-7788-9900-aabbccddeeff';
        const part = 4 * 1024 ** 2;
        const payload = new TextEncoder().encode(JSON.stringify({ text: '测试'.repeat(3000000) }));
        let count = 0,
          marker = '',
          stage = 'frame';
        setTimeout(() => resolve({ stage, count, marker }), 10000);
        window.addEventListener('message', (e) => {
          if (e.data?.done) return resolve({ value: e.data.done, count, marker });
          if (e.data?.type !== 'astrion.ready') return;
          stage = 'init';
          const port = e.ports[0];
          port.onmessage = ({ data: d }) => {
            stage = d.type;
            if (d.type === 'failed') resolve(d.message);
            if (d.type !== 'fetch') return;
            count++;
            const first = d.path === '/api/conversations/conv_test/bootstrap';
            if (first) marker = new Headers(d.headers).get('x-requested-with');
            const pos = Number(d.path.split('/').pop());
            const data = first
              ? new TextEncoder().encode(
                  JSON.stringify({ key, part, size: payload.length, mime: 'application/json' })
                ).buffer
              : payload.slice(pos, pos + part).buffer;
            port.postMessage(
              {
                type: 'reply',
                id: d.id,
                status: 200,
                headers: [
                  [
                    'content-type',
                    first ? 'application/vnd.astrion.parts+json' : 'application/octet-stream'
                  ]
                ],
                data
              },
              [data]
            );
          };
          port.postMessage({
            type: 'init',
            path: '/new',
            local: [],
            session: [],
            assets: '/d/static/',
            html: '<main id="app"><div>test</div></main><script src="/static/security.js"></script><script src="/static/app.js"></script>'
          });
        });
        const frame = document.createElement('iframe');
        frame.sandbox = 'allow-scripts';
        frame.src = '/frame#astrion-frame=' + key;
        document.body.append(frame);
      })
  );
  console.log('WebKit', browser.version(), result);
  assert.deepEqual(result, { value: 'exact', count: 6, marker: 'Astrion-Parts-1' });
} finally {
  await browser.close();
}
