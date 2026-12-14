import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { runInNewContext } from 'node:vm';
import { compile } from 'sass';
import postcss from 'postcss';
import ts from 'typescript';
import * as layout from '../../static/src/components/chat/quickdock/narrowLayout.ts';

const source = (path) => new URL(`../../static/src/${path}`, import.meta.url);
const guard = ts.transpileModule(readFileSync(source('app/methods/ui/narrowLayout.ts'), 'utf8'), {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
}).outputText;

function setup(t) {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const box = { width: 0, height: 720 };
  const parent = { clientWidth: 360 };
  const chat = { getBoundingClientRect: () => box, parentElement: parent };
  const browser = { resizing: false };
  const dock = {
    userCollapsed: false,
    quickGroupForced: false,
    get expanded() { return !this.userCollapsed; },
    resetTransient() {}
  };
  const dom = {
    body: { style: {} },
    leaving: false,
    querySelector(selector) {
      if (selector === '.chat-container') return chat;
      if (selector === '.right-panels-slide-leave-active' && this.leaving) return {};
      return null;
    }
  };
  globalThis.document = dom;
  t.after(() => { delete globalThis.document; });
  const modules = {
    '../../../stores/quickDock': { useQuickDockStore: () => dock },
    '../../../stores/preview': { usePreviewStore: () => ({ closeWithQuickDock() {} }) },
    '../../../stores/nativeBrowser': { useNativeBrowserStore: () => browser },
    '../../../components/chat/quickdock/narrowLayout': layout
  };
  const exports = {};
  runInNewContext(guard, {
    exports, require: (name) => modules[name], document: dom, setTimeout, clearTimeout
  });
  const app = {
    ...exports.narrowLayoutMethods,
    terminalPanelOpen: true,
    gitChangesPanelOpen: true,
    closeTerminalPanel() { this.terminalPanelOpen = false; },
    closeGitChangesPanel() { this.gitChangesPanelOpen = false; }
  };
  return { app, box, parent, dock, dom, browser };
}

test('浏览器挤至零宽，先收快捷组，复查仍为零时收终端和 Git', (t) => {
  const { app, dock } = setup(t);
  app.runNarrowLayoutCheck();
  assert.equal(dock.userCollapsed, true);
  assert.equal(app.terminalPanelOpen, true);
  t.mock.timers.tick(500);
  t.mock.timers.tick(120);
  assert.equal(app.terminalPanelOpen, false);
  assert.equal(app.gitChangesPanelOpen, false);
});

test('快捷组收起后恰好留出 300px，保留终端', (t) => {
  const { app, dock, box } = setup(t);
  app.runNarrowLayoutCheck();
  assert.equal(dock.userCollapsed, true);
  box.width = 300;
  t.mock.timers.tick(500);
  t.mock.timers.tick(120);
  assert.equal(app.terminalPanelOpen, true);
});

test('不可测的布局跳过，真正被挤到零宽才折叠，强制展开仍然有效', (t) => {
  const { app, dock, box, parent } = setup(t);
  box.height = 0;
  app.runNarrowLayoutCheck();
  assert.equal(dock.userCollapsed, false);
  box.height = 720;
  parent.clientWidth = 0;
  app.runNarrowLayoutCheck();
  assert.equal(dock.userCollapsed, false);
  parent.clientWidth = 360;
  dock.quickGroupForced = true;
  app.runNarrowLayoutCheck();
  assert.equal(dock.userCollapsed, false);
  assert.equal(app.terminalPanelOpen, false);
});

test('拖动浏览器及手动关闭终端期间不根据过渡宽度误收快捷组', (t) => {
  const { app, dock, box, dom, browser } = setup(t);
  browser.resizing = true;
  app.runNarrowLayoutCheck();
  browser.resizing = false;
  app.closeTerminalPanel();
  app.closeGitChangesPanel();
  dom.leaving = true;
  box.width = 130;
  app.runNarrowLayoutCheck();
  dom.leaving = false;
  box.width = 360;
  t.mock.timers.tick(120);
  assert.equal(dock.userCollapsed, false);
});

test('终端退场后仍不足 300px，即使没有新尺寸事件也会复查', (t) => {
  const { app, dock, box, dom } = setup(t);
  app.closeTerminalPanel();
  app.closeGitChangesPanel();
  dom.leaving = true;
  app.runNarrowLayoutCheck();
  assert.equal(dock.userCollapsed, false);
  dom.leaving = false;
  box.width = 299;
  t.mock.timers.tick(120);
  assert.equal(dock.userCollapsed, true);
});

test('原生网页保持透明，浏览器导航栏全宽铺底，内容列不越过浏览器边界', () => {
  function styles(file) {
    return postcss.parse(compile(fileURLToPath(source(file))).css);
  }
  function declaration(css, selector, property) {
    let value;
    css.walkRules((rule) => {
      if (!rule.selectors.includes(selector)) return;
      rule.walkDecls(property, (decl) => { value = decl.value; });
    });
    return value;
  }
  const panel = styles('components/browser/browser-panel.scss');
  const shell = styles('styles/layout/_app-shell.scss');
  assert.equal(declaration(panel, 'html.nb-native-overlay .nb-surface', 'background'), 'transparent');
  assert.equal(declaration(panel, '.nb-toolbar', 'background'), 'var(--surface-base)');
  assert.equal(declaration(shell, '.native-browser-visible > .main-container', 'overflow-x'), 'clip');
});
