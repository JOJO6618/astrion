import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';
import { MainContentSurface } from '../../desktop-electron/src/views/content-surface.js';
import { ViewManager } from '../../desktop-electron/src/views/manager.js';

const read = path => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8');
const tokens = read('static/src/styles/base/_tokens.scss');
const radius = Number(tokens.match(/--desktop-content-radius:\s*(\d+)px/)[1]);
const page = key => ({ key, kind: 'page', page_type: key, route: `/${key}` });
const conv = key => ({ key, kind: 'conv', conversation_id: `conv_${key}`, workspace_id: 'work' });

function fixture(t) {
  const colors = [];
  const plate = {
    setBackgroundColor(color) { colors.push(color); },
    setBorderRadius(value) { this.radius = value; },
    setBounds(value) { this.bounds = value; }
  };
  const surface = new MainContentSurface(plate, 'base', 'group');
  const view = () => ({
    webContents: { isDestroyed: () => false, getZoomFactor: () => 1, send() {}, close() {} },
    setVisible(value) { this.visible = value; },
    setBounds(value) { this.bounds = value; }
  });
  const chrome = view();
  const root = {
    children: [chrome],
    removeChildView(child) { this.children = this.children.filter(v => v !== child); },
    addChildView(child) { this.removeChildView(child); this.children.push(child); }
  };
  const window = {
    contentView: root, isDestroyed: () => false, isFocused: () => false,
    getContentBounds: () => ({ width: 1200, height: 800 })
  };
  const manager = new ViewManager({
    origin: 'http://localhost', window, chromeView: chrome, contentSurface: surface,
    createView: view, maxViews: 1, timers: { set() {}, clear() {} }
  });
  t.after(() => manager.dispose());
  manager.setSidebarWidth(44);
  const tabs = [conv('one'), conv('two'), ...['settings', 'git', 'schedules', 'workflows', 'asta'].map(page)];
  let revision = 0;
  const open = key => manager.handleSnapshot({ revision: ++revision, tabs, active_key: key });
  return { manager, surface, root, chrome, plate, colors, open };
}

test('cold creation, eviction, warm reuse and optimistic rollback keep a single surface', t => {
  const { manager, root, chrome, plate, colors, open } = fixture(t);
  open('one');
  const first = manager.getActiveView();
  open('two');
  assert.equal(manager.entries.has('one'), false);
  open('one');
  assert.notEqual(manager.getActiveView(), first);
  assert.equal(manager.realEntries().length, 1);
  assert.deepEqual(colors, ['base']);
  manager.show('settings', 'click');
  const settings = manager.getActiveView();
  assert.equal(colors.at(-1), 'group');
  manager.settleShow('click');
  assert.equal(colors.at(-1), 'base');
  open('settings');
  assert.equal(manager.getActiveView(), settings);
  open('git');
  open('schedules');
  open('workflows');
  open('asta');
  assert.deepEqual(colors, ['base', 'group', 'base', 'group', 'base']);
  assert.deepEqual(root.children.slice(0, 2), [chrome, plate]);
  assert.equal(root.children.filter(v => v === plate).length, 1);
});

test('sidebar, theme, zoom and native overlays keep the page above its matching surface', t => {
  const { manager, surface, root, chrome, plate, colors, open } = fixture(t);
  open('settings');
  assert.equal(plate.radius, radius);
  assert.deepEqual(plate.bounds, { x: 44, y: 46, width: 1156 + radius, height: 754 });
  const browser = {};
  root.addChildView(browser);
  manager.setChromeOverlay(true);
  assert.equal(root.children.at(-1), chrome);
  manager.setSidebarWidth(320);
  manager.setChromeOverlay(false);
  const content = manager.getActiveView();
  assert.deepEqual(root.children, [chrome, plate, content, browser]);
  assert.deepEqual(content.bounds, { x: 320, y: 46, width: 880, height: 754 });
  assert.deepEqual(plate.bounds, { ...content.bounds, width: 880 + radius });
  surface.setColors('base2', 'group2');
  assert.equal(colors.at(-1), 'group2');
  chrome.webContents.getZoomFactor = () => 1.25;
  manager.layout();
  assert.equal(plate.radius, Math.round(radius * 1.25));
  assert.equal(plate.bounds.width, content.bounds.width + plate.radius);
  open('one');
  assert.equal(colors.at(-1), 'base2');
});

test('HTML enables clipping before styles and keeps the avatar exclusive to history', () => {
  const html = read('static/index.html');
  const script = html.split('<link rel="stylesheet"')[0].match(/<script>([\s\S]*?)<\/script>/)[1];
  const firstPaint = (path, desktop = true, search = '?tab=x') => {
    const flags = new Set();
    const root = { classList: { add: name => flags.add(name) }, setAttribute: name => flags.add(name) };
    runInNewContext(script, {
      window: { astrionShell: desktop ? { persistentSidebar: true } : undefined, __ASTRION_INITIAL_THEME__: 'dark' },
      document: { documentElement: root }, location: { pathname: path, search }, URLSearchParams
    });
    return flags;
  };
  for (const path of ['/settings/general', '/workflows', '/schedules', '/git', '/asta', '/new', '/chat/new']) {
    assert.deepEqual([...firstPaint(path)].sort(), ['data-theme', 'desktop-workspace'], path);
  }
  for (const path of ['/20261216_180707_851', '/chat/20261216_180707_851']) {
    const flags = firstPaint(path);
    assert.ok(flags.has('desktop-workspace') && flags.has('data-initial-conversation-opening'));
    assert.ok(!firstPaint(path, false).has('desktop-workspace'));
    assert.ok(!firstPaint(path, true, '').has('desktop-workspace'));
  }
});
