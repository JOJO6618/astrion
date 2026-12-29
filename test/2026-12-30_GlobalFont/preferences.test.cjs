// Run after npm run build, from the repository root.
const test = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const vm = require('node:vm');
const { buildSync } = require('esbuild');
const postcss = require('postcss');

const fontModule = buildSync({
  entryPoints: ['static/src/utils/conversationFontSize.ts'],
  bundle: true,
  external: ['vue'],
  format: 'cjs',
  write: false
}).outputFiles[0].text;

function view(cache, includeConversationSize = false) {
  const module = { exports: {} };
  const listeners = {};
  const addEventListener = (type, listener) => { listeners[type] = listener; };
  const dataset = {};
  const style = new Map();
  vm.runInNewContext(fontModule, {
    module, require,
    window: { addEventListener },
    document: {
      addEventListener, visibilityState: 'visible',
      documentElement: { dataset, style: { setProperty: (k, v) => style.set(k, v) } }
    },
    localStorage: { getItem: k => cache.get(k) ?? null, setItem: (k, v) => cache.set(k, v) }
  });
  const fonts = module.exports;
  fonts.installFontPreferences({ includeConversationSize });
  return { fonts, dataset, style, listeners };
}

const key = 'astrion.conversationFontFamily';
test('fresh view, pending selection, same-origin updates, stale response and reload', () => {
  const cache = new Map([['astrion.conversationFontSize', '24']]);
  const main = view(cache, true);
  const shell = view(cache);
  assert.equal(main.fonts.conversationFontFamily.value, 'sans-serif');
  assert.equal(main.style.get('--conversation-font-preference'), '1.6');
  assert.equal(shell.style.size, 0);
  main.fonts.selectConversationFontFamily('serif');
  shell.listeners.storage({ key });
  assert.equal(shell.dataset.conversationFont, 'serif');
  const reopened = view(cache);
  assert.equal(reopened.dataset.conversationFont, 'serif');
  reopened.fonts.hydrateConversationFontFamily('sans-serif', cache.get(key));
  assert.equal(reopened.dataset.conversationFont, 'serif');
  main.fonts.confirmConversationFontFamilySaved('serif');
  assert.equal(cache.get(key), 'serif');
  main.fonts.selectConversationFontFamily('sans-serif');
  shell.listeners.visibilitychange();
  assert.equal(shell.dataset.conversationFont, 'sans-serif');
  assert.equal(main.style.get('--conversation-font-preference'), '1.6');
});

test('Quick Chat keeps the latest IPC selection during a stale preferences request', () => {
  const quick = view(new Map());
  quick.fonts.receiveConversationFontFamily('serif');
  quick.fonts.hydrateConversationFontFamily('sans-serif', null);
  assert.equal(quick.dataset.conversationFont, 'serif');
  quick.fonts.receiveConversationFontFamily('sans-serif');
  assert.equal(quick.dataset.conversationFont, 'sans-serif');
});

test('all shipped app entries apply the same font to text and form controls', () => {
  const dist = 'static/dist/';
  const manifest = JSON.parse(readFileSync(dist + '.vite/manifest.json', 'utf8'));
  const entries = Object.entries(manifest).filter(([, entry]) => entry.isEntry);
  assert.ok(entries.length >= 6);
  for (const [name, entry] of entries) {
    const rules = new Map();
    const controls = new Set();
    const visited = new Set();
    function visit(part) {
      if (visited.has(part)) return;
      visited.add(part);
      for (const file of part.css || []) {
        postcss.parse(readFileSync(dist + file, 'utf8')).walkDecls(decl => {
          if (decl.prop === '--app-font-family') rules.set(decl.parent.selector, decl.value);
          if (decl.prop === 'font-family' && decl.value === 'var(--app-font-family)') {
            for (const selector of decl.parent.selectors) controls.add(selector);
          }
        });
      }
      for (const id of part.imports || []) visit(manifest[id]);
    }
    visit(entry);
    assert.match(rules.get(':root'), /system-ui.*sans-serif$/, name);
    const serif = [...rules].find(([selector]) => /data-conversation-font=["']?serif/.test(selector));
    assert.match(serif?.[1], /Iowan Old Style.*Songti SC.*SimSun.*Noto Serif CJK SC/, name);
    for (const tag of ['body', 'button', 'input', 'textarea', 'select']) assert.ok(controls.has(tag), `${name} ${tag}`);
  }
});
