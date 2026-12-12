// Run after npm run build. All requests, including desktop navigation, stay in Playwright.
import { test } from 'node:test';
import { readFileSync } from 'node:fs';
import { chromium, expect } from '@playwright/test';

const dist = process.env.SIDEBAR_TEST_DIST || 'static/dist';
const entry = JSON.parse(readFileSync(`${dist}/.vite/manifest.json`))['static/src/chrome.ts'];
const html = readFileSync('static/chrome.html', 'utf8')
  .replace('assets/chrome.js', entry.file)
  .replace('assets/chrome.css', entry.css[0]);

function tab(id, workspace = 'dev', running = true) {
  return {
    key: id,
    kind: 'conv',
    conversation_kind: 'agent',
    workspace_id: workspace,
    conversation_id: `conv_${id}`,
    title: id,
    running,
    placement: 'main'
  };
}

async function fixture(t, preferences = {}) {
  const browser = await chromium.launch();
  t.after(() => browser.close());
  const page = await browser.newPage();
  page.on('pageerror', (error) => t.diagnostic(error.message));
  await page.addInitScript(() => {
    window.__ASTRION_DESKTOP__ = window.__ASTRION_CHROME__ = true;
    window.astrionShell = { setSidebarWidth() {}, persistentSidebar: true };
  });
  const state = {
    active_key: 'Alpha',
    tabs: [tab('Alpha'), tab('Beta'), tab('Idle', 'dev', false)],
    activity: [tab('Closed'), tab('Other', 'other'), tab('BackgroundChat', '')]
  };
  await page.route('**/*', (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path === '/chrome') return route.fulfill({ contentType: 'text/html', body: html });
    if (path.startsWith('/static/dist/assets/'))
      return route.fulfill({ path: dist + path.slice(12) });
    if (path === '/static/security.js') return route.fulfill({ path: 'static/security.js' });
    const reply = (data) => route.fulfill({ json: { success: true, data } });
    switch (path) {
      case '/api/conversation-tabs':
        return route.fulfill({
          json: { success: true, revision: 1, active_key: state.active_key, tabs: state.tabs }
        });
      case '/api/host/workspaces':
        return reply({
          default_workspace_id: 'default',
          workspaces: ['dev', 'default', 'other'].map((workspace_id) => ({
            workspace_id,
            label: workspace_id
          }))
        });
      case '/api/personalization':
        return reply(preferences);
      case '/api/chat/conversations':
        return reply([
          { id: 'conv_Chat', title: 'Chat' },
          { id: 'conv_Closed', title: 'Closed' }
        ]);
      case '/api/conversations':
        return reply({
          conversations: ['Alpha', 'Beta', 'Idle', 'Closed'].map((title) => ({
            id: `conv_${title}`,
            title
          }))
        });
      case '/api/tasks':
        // Browser session's default workspace is idle even though dev is busy.
        return reply([]);
      case '/api/conversation-tabs/activity':
        return reply(
          state.activity.map((row) => ({
            ...row,
            run_id: `run_${row.key}`,
            run_status: row.running ? 'running' : 'succeeded'
          }))
        );
      default:
        return reply({});
    }
  });
  await page.goto('http://localhost/chrome');
  await page.locator('.conversation-sidebar-toggle').first().hover();
  const row = (name) => page.locator('.conversation-item').filter({ hasText: name });
  const spinner = (name) => row(name).locator('.conversation-running-loader');
  await expect(row('Alpha').first()).toBeVisible();
  return { state, page, row, spinner };
}

test('switching focus keeps both running tabs spinning before the activity poll catches up', async (t) => {
  const { state, row, spinner } = await fixture(t);
  await expect(spinner('Alpha')).toBeVisible();
  state.active_key = 'Beta';
  await expect(row('Beta')).toHaveClass(/\bactive\b/);
  await expect(spinner('Beta')).toBeVisible();
  await expect(spinner('Alpha')).toBeVisible();
  await expect(spinner('Alpha')).toHaveCSS('animation-play-state', 'running');
  await expect(spinner('Alpha')).toHaveCSS('animation-name', 'conversation-running-rotation');
  await expect(spinner('Idle')).toHaveCount(0);
  state.tabs[0].running = false;
  await expect(spinner('Alpha')).toHaveCount(0);
  await expect(spinner('Beta')).toBeVisible();
});

test('closed tabs and other workspaces follow global activity through completion', async (t) => {
  const { state, page, row, spinner } = await fixture(t);
  await expect(spinner('Closed')).toBeVisible();
  const other = page.locator('.running-task-row').filter({ hasText: 'Other' });
  await expect(other.locator('.conversation-running-loader')).toBeVisible();
  state.activity[0].running = false;
  await expect(row('Closed').locator('.conversation-complete-check')).toBeVisible();
  await expect(spinner('Closed')).toHaveCount(0);
  await expect(other.locator('.conversation-running-loader')).toBeVisible();
});

test('pins and grouped rows distinguish identical IDs in different workspaces', async (t) => {
  const { page } = await fixture(t, {
    group_sidebar_by_workspace: true,
    sidebar_pinned_conversations: [{ workspace_id: 'dev', conversation_id: 'conv_Beta' }]
  });
  const group = (label) =>
    page.locator('.workspace-group').filter({
      has: page.locator('.workspace-group-label', { hasText: label })
    });
  const alpha = (label) => group(label).locator('.conversation-item').filter({ hasText: 'Alpha' });
  await expect(
    page.locator('.conversation-pinned-list .conversation-running-loader')
  ).toBeVisible();
  await expect(alpha('dev').locator('.conversation-running-loader')).toBeVisible();
  await expect(alpha('default')).toBeVisible();
  await expect(alpha('default').locator('.conversation-running-loader')).toHaveCount(0);
  await group('dev').locator('.workspace-group-toggle').click();
  await page.locator('.conversation-sidebar-toggle').first().hover();
  await expect(group('dev').locator('.workspace-running-loader')).toBeVisible();
});

test('Chat does not inherit a running Agent conversation with the same ID', async (t) => {
  const { state, page, spinner, row } = await fixture(t);
  await expect(spinner('Closed')).toBeVisible();
  state.tabs.push({ ...tab('Chat', ''), conversation_kind: 'chat' });
  state.active_key = 'Chat';
  await expect(spinner('Chat')).toBeVisible();
  await expect(row('Closed')).toBeVisible();
  await expect(spinner('Closed')).toHaveCount(0);
  await expect(page.locator('.running-task-section')).toHaveCount(0);
});
