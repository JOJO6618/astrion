import { test } from 'node:test';
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import { build } from 'vite';
import vue from '@vitejs/plugin-vue';

// Use the real Vue runtime and card observer with isolated, synthetic data. No Host or model required.
test('completed content keeps its DOM while the tail streams', async (t) => {
  const bundle = await build({
    configFile: false,
    logLevel: 'error',
    plugins: [vue()],
    define: { 'process.env.NODE_ENV': JSON.stringify('production') },
    resolve: { alias: { '@': resolve('static/src') } },
    build: {
      write: false,
      minify: false,
      lib: {
        entry: fileURLToPath(new URL('./fixture.js', import.meta.url)),
        name: 'fixtureApp',
        formats: ['iife']
      }
    }
  });
  const script = [bundle]
    .flat()
    .flatMap((b) => b.output)
    .find((item) => item.type === 'chunk').code;
  const browser = await chromium.launch();
  t.after(() => browser.close());
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.route('**/*', (route) => {
    const url = route.request().url();
    if (url === 'https://fixture.test/')
      return route.fulfill({
        contentType: 'text/html',
        body: '<div class="messages-area"><div id="fixture" class="text-content"></div></div>'
      });
    if (url.endsWith('.svg'))
      return route.fulfill({
        contentType: 'image/svg+xml',
        body: '<svg xmlns="http://www.w3.org/2000/svg" width="42" height="32"/>'
      });
    return route.fulfill({ contentType: 'text/plain', body: 'file contents' });
  });
  await page.goto('https://fixture.test/');
  await page.addScriptTag({ content: script });
  assert.deepEqual(errors, []);
  const image = '<show_image src="https://fixture.test/image.svg" alt="test" />';
  const file = '<show_file path="test.txt"></show_file>';
  const table = '| A | B |\n|---|---|\n| one | two |\n\n';
  const code = '```js\nconst n = 1;\n```\n\n';
  const html = '<show_html ratio="16:9" js="on"><p>test</p></show_html>';
  const ui = '<show_ui js="off"><p>hello</p></show_ui>';
  const cases = [
    ['image', image, 'show_image img'],
    ['inline image', `before ${image}`, 'show_image img'],
    ['list image', `- ${image}`, 'li show_image img'],
    ['two images', `${image}\n${image}`, 'show_image img', 2],
    ['inline math', 'formula $x^2$', '.math-inline .katex'],
    ['citation', 'result【file:test.txt】', '.md-citation-chip'],
    ['ordinary Markdown image', '![test](https://fixture.test/image.svg)', 'img'],
    ['download', '[file](download://test.txt)', 'a[data-download]'],
    ['static HTML', html.replace('js="on"', 'js="off"'), 'show_html > *'],
    ['static UI', ui, '.inline-ui__static'],
    ['script UI', ui.replace('js="off"', 'js="on"'), '.inline-ui__frame'],
    ['file', file, 'show_file .show-file-card'],
    ['table', table, 'table'],
    ['code', code, 'pre code'],
    ['HTML', html, 'show_html iframe'],
    [
      'all before first UI',
      [image, file, table, code, html].join('\n\n'),
      'show_image img, show_file > *, table, pre code, show_html iframe',
      5
    ],
    ['Asta', table + code, 'table, pre code', 2, true]
  ];
  for (const [name, prefix, selector, count = 1, asta = false] of cases) {
    await t.test(name, async () => {
      const report = await page.evaluate(
        async ({ prefix, selector, ui, asta }) => {
          const { update } = window.fixture;
          await update('', true, asta);
          await update(prefix, true, asta);
          const root = document.querySelector('#fixture');
          const nodes = [...root.querySelectorAll(selector)];
          const lost = [];
          let content = prefix;
          for (const part of [
            ' next',
            ' more',
            '\n\n',
            ui.slice(0, 6),
            ui.slice(6),
            '\n\nend',
            ''
          ]) {
            content += part;
            await update(content, !!part, asta);
            const now = [...root.querySelectorAll(selector)];
            nodes.forEach((node, i) => {
              if (node !== now[i] && !lost[i])
                lost[i] = `${node.tagName} at ${JSON.stringify(part)}`;
            });
          }
          return { count: nodes.length, lost, tail: root.textContent.includes('end') };
        },
        { prefix, selector, ui, asta }
      );
      assert.deepEqual(report, { count, lost: [], tail: true });
    });
  }
  await t.test(
    'table scroll and cell styles stay put, the next rows and changed sources still render',
    async () => {
      const result = await page.evaluate(
        async ({ table, image, file }) => {
          const { update } = window.fixture;
          await update(table.trimEnd());
          const growing = table.trimEnd() + '\n| three | four |\n\n';
          await update(growing);
          const scroll = document.querySelector('.md-table-scroll');
          scroll.style.cssText = 'width:60px;overflow:auto';
          const grid = scroll.querySelector('table');
          grid.style.minWidth = '400px';
          await update(growing + 'start');
          scroll.scrollLeft = 50;
          let changes = 0;
          const observer = new MutationObserver((records) => (changes += records.length));
          observer.observe(grid, { attributes: true, subtree: true, attributeFilter: ['style'] });
          await update(growing + 'start more');
          const measured = [grid.tBodies[0].rows.length, scroll.scrollLeft, changes];
          observer.disconnect();
          await update(image);
          await update(image.replace('image.svg', 'second.svg'));
          const url = document.querySelector('show_image img').src;
          await update(file.replace('test.txt', 'new.txt'));
          const path = document.querySelector('show_file').getAttribute('path');
          await update('`' + image + '` and `' + file + '`');
          return [
            measured,
            url,
            path,
            [...document.querySelectorAll('code')].map((node) => node.textContent)
          ];
        },
        { table, image, file }
      );
      assert.deepEqual(result, [
        [2, 50, 0],
        'https://fixture.test/second.svg',
        'new.txt',
        [image, file]
      ]);
    }
  );
  await t.test('HTML script runs once through subsequent text and UI', async () => {
    const times = await page.evaluate(
      async ({ html, ui }) => {
        let count = 0;
        window.addEventListener('message', (e) => {
          if (e.data === 'fixture-ready') count++;
        });
        const content =
          'prefix\n\n' +
          html.replace('<p>test</p>', `<script>parent.postMessage('fixture-ready','*')</script>`);
        await window.fixture.update(content);
        for (let i = 0; i < 30 && !count; i++) await new Promise((r) => setTimeout(r, 20));
        for (const part of [' next', ' next more', ' next more\n\n' + ui])
          await window.fixture.update(content + part);
        await window.fixture.update(content + ' next more\n\n' + ui, false);
        return count;
      },
      { html, ui }
    );
    assert.equal(times, 1);
  });
  await t.test(
    'file label and summary layouts preserve original values and escape markup',
    async () => {
      const data = await page.evaluate(() => {
        const { fileLabel, summary, summaryRows } = window.fixture;
        return [
          fileLabel('@worktree/rYQ/src/real·file.ts'),
          summary('A', 'B'),
          summaryRows('<x>', 'A/B'),
          summaryRows('', 'one'),
          summary('')
        ];
      });
      assert.equal(data[0], 'real·file.ts');
      assert.match(data[1], /<span>A<\/span> <span>B<\/span>/);
      assert.match(data[2], /tool-result-summary--stacked.*&lt;x&gt;/);
      assert.doesNotMatch(data[3], /stacked/);
      assert.equal(data[4], '');
    }
  );
  await t.test('connected provider hides URL until details opened', async () => {
    await page.evaluate(() => window.fixture.mountProviders());
    const row = page.locator('.providers-row').first();
    assert.match(await row.innerText(), /34/);
    assert.doesNotMatch(await row.innerText(), /example\.test/);
    await row.locator('button').click({ timeout: 2000 });
    await page
      .locator('.ui-menu-item')
      .filter({ hasText: /查看详情|View details/ })
      .click({ timeout: 2000 });
    assert.equal(
      await page.locator('.ui-dialog-code').innerText({ timeout: 2000 }),
      'https://example.test/api'
    );
    await page.keyboard.press('Escape');
    await page.locator('.ui-dialog').waitFor({ state: 'hidden', timeout: 2000 });
  });
  assert.deepEqual(errors, []);
});
