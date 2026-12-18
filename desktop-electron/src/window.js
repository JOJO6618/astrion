// 主窗口与多内容视图管理（对齐 Tauri 壳的双 webview 架构，扩展为每标签一个内容视图）。
//
// 布局：BaseWindow（无标题栏，红绿灯悬浮于 chrome 条上）
//   ├─ chrome 视图：顶部固定 46px 独立对话标签条（加载 /chrome，常驻——
//   │   内容视图切换/刷新/进设置页都不会让它重载或闪动，这是独立视图结构的
//   │   存在理由，用户明确要求保留）
//   ├─ 主窗口圆角底板：原生 View，常驻在所有内容视图下方
//   └─ 内容视图 × N：每个标签一个 WebContentsView，加载 http://127.0.0.1:<port>/…?tab=<key>
//       （前后端同源，cookie/CSRF 零改动）。显示/隐藏/LRU/预热由 views/manager.js 的
//       ViewManager 按后端导航快照收敛（设计见 docs/desktop_multi_view.md）。
//
// 导航规则（移植自 Tauri on_navigation）：
//   - 回环地址（127.0.0.1/localhost/[::1]，任意端口）一律放行——预览面板 iframe
//     （独立预览服务器/dev server）就是回环非同源，拦截会把预览顶去系统浏览器；
//   - 其余 http(s) 导航拦下转交系统默认浏览器；
//   - window.open 一律拦截：http(s) 转系统浏览器（预览面板「外部打开」按钮由此
//     在桌面端真正可用，Tauri 壳下是静默失败的）。

import { app, BaseWindow, ipcMain, nativeTheme, screen, shell, View, WebContentsView } from 'electron';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { cancelSpeech } from './speech/controller.js';
import { broadcastQuickConversationFont, quickEnabled } from './quick/controller.js';
import { isUpdaterInstalling } from './updater-state.js';
import { NativeBrowser } from './browser/index.js';
import { setBrowserSurfaceColor } from './browser/geometry.js';
import { popoutScopeId } from './browser/policy.js';
import { desktopSupported, windowChromeOptions } from './platform.js';
import { ViewManager } from './views/manager.js';
import { MainContentSurface } from './views/content-surface.js';
import { createDetachedWindow, applyDetachedChromeTheme } from './views/detached-window.js';
import { CHROME_STRIP_HEIGHT } from './views/layout.js';
import { initialMainWindowBounds, watchMainWindowWorkArea } from './views/work-area.js';
import { conversationKey } from './conversation-activity.js';
import { broadcastConversationNotificationTheme, watchConversationNotificationFocus } from './conversation-notifications.js';
import { registerNotificationSettingsIpc } from './notification-settings.js';
import { createStartupView } from './startup-view.js';

export { CHROME_STRIP_HEIGHT };

let appQuitting = false;
app.on('before-quit', () => { appQuitting = true; });
const __dirname = path.dirname(fileURLToPath(import.meta.url));

/** @type {BaseWindow | null} */
let mainWindow = null;
/** @type {ViewManager | null} */
let views = null;
/** @type {WebContentsView | null} */
let chromeView = null;
let nativeBrowser = null;
let backendPort = null;
let startupView = null;
let startupDeadline = null;
const readyStartupContents = new WeakSet();

// 内容和主窗口底层分别跟随 --surface-base / --chrome-bar-bg。
const DEFAULT_SURFACE = '#faf9f5';
const DEFAULT_BACKDROP = '#e8e0d2';
const SURFACE_PATTERN = /^#[a-f\d]{6}$/i;
const normalizeSurface = value => typeof value === 'string' && SURFACE_PATTERN.test(value) ? value.toLowerCase() : '';
const surfaceFile = () => path.join(app.getPath('userData'), 'window-surface.json');
const recencyFile = () => path.join(app.getPath('userData'), 'view-recency.json');
let surfaceColor = DEFAULT_SURFACE;
let groupColor = DEFAULT_SURFACE;
let backdropColor = DEFAULT_BACKDROP;
function loadSurfaceColors() {
  try {
    const saved = JSON.parse(fs.readFileSync(surfaceFile(), 'utf8'));
    return { color: normalizeSurface(saved.color) || DEFAULT_SURFACE, backdrop: normalizeSurface(saved.backdrop) || DEFAULT_BACKDROP, group: normalizeSurface(saved.group) };
  } catch {
    return { color: DEFAULT_SURFACE, backdrop: DEFAULT_BACKDROP };
  }
}

// 主题键的记忆：后端端口可能变，localStorage 按 origin（含端口）隔离，
// 新 origin 读不到用户主题，首帧只能先按 classic 画（顶部条与对话区会短暂不一致）。
// 壳层记住上次主题，preload 在页面脚本执行前同步取走，供首屏内联脚本使用。
const THEME_KEYS = new Set(['classic', 'light', 'dark']);
const themeFile = () => path.join(app.getPath('userData'), 'theme.json');
let themeKey = '';
function currentThemeKey() {
  if (!themeKey) {
    try {
      const saved = JSON.parse(fs.readFileSync(themeFile(), 'utf8')).theme;
      themeKey = THEME_KEYS.has(saved) ? saved : '';
    } catch { /* 首次启动或文件损坏：交给页面默认值 */ }
  }
  return themeKey;
}
function saveThemeKey(next) {
  if (!THEME_KEYS.has(next) || next === themeKey) return;
  themeKey = next;
  fs.promises.writeFile(themeFile(), JSON.stringify({ theme: next }), { mode: 0o600 }).catch(() => {});
}

function loadRecency() {
  try {
    const value = JSON.parse(fs.readFileSync(recencyFile(), 'utf8'));
    if (value && typeof value === 'object' && !Array.isArray(value)) {
      return Object.fromEntries(Object.entries(value).filter(([, at]) => Number.isFinite(at)));
    }
  } catch { /* 首次启动或文件损坏：按标签栏顺序预热 */ }
  return {};
}
function saveRecency(value) {
  fs.promises.writeFile(recencyFile(), JSON.stringify(value), { mode: 0o600 }).catch(() => {});
}
function applySurfaceColor(color, backdrop, group) {
  color = normalizeSurface(color);
  if (!color || !mainWindow || mainWindow.isDestroyed()) return;
  backdrop = normalizeSurface(backdrop) || backdropColor;
  group = normalizeSurface(group) || color;
  if (color !== surfaceColor || backdrop !== backdropColor || group !== groupColor) {
    surfaceColor = color;
    backdropColor = backdrop;
    groupColor = group;
    views?.contentSurface.setColors(color, group);
    fs.promises.writeFile(surfaceFile(), JSON.stringify({ color, backdrop, group }), { mode: 0o600 }).catch(() => {});
  }
  mainWindow.setBackgroundColor(backdrop);
  mainWindow.contentView.setBackgroundColor(backdrop);
  // 独立对话窗口同步着色（Windows 原生三大键走标签栏/文字色）。
  for (const window of views?.detachedWindows.values() || []) {
    if (window.isDestroyed()) continue;
    window.setBackgroundColor(color);
    window.contentView.setBackgroundColor(color);
    applyDetachedChromeTheme(window, nativeBrowser?.chromeColor || color, nativeBrowser?.textColor || '');
  }
  if (nativeBrowser) { setBrowserSurfaceColor(nativeBrowser, color); nativeBrowser.layout(); }
}

/** IPC 来源必须是受管视图的顶层 frame（预览 iframe 等子 frame 不可信）。 */
const fromMainFrame = (event) => event.senderFrame === event.sender.mainFrame;
import { registerComputer } from './computer-use/index.js';
const fromContentView = (event) => !!views && fromMainFrame(event) && views.isManagedView(event.sender);
const fromChrome = (event) => !!views && fromMainFrame(event) && views.isChrome(event.sender);

// 设置页专用通道：受管内容视图 + 顶层 frame + 后端同源 /settings 路由。
// preload 会把读写桥暴露给所有内容视图，这里再收窄到设置页，避免对话页/子 frame 改壳层开关。
const fromSettingsView = (event) => {
  if (!fromContentView(event)) return false;
  let url;
  try {
    url = new URL(event.senderFrame.url);
  } catch {
    return false;
  }
  if (!backendPort || url.origin !== `http://127.0.0.1:${backendPort}`) return false;
  return url.pathname === '/settings' || url.pathname.startsWith('/settings/');
};
registerNotificationSettingsIpc(fromSettingsView);
registerComputer(event => fromContentView(event) && !!backendPort &&
  new URL(event.senderFrame.url).origin === `http://127.0.0.1:${backendPort}`,
  fromSettingsView);

ipcMain.on('shell:conversation-font-size', (event, size) => {
  if (!fromSettingsView(event) || !Number.isInteger(size) || size < 13 || size > 24) return;
  views.broadcastConversationFont('size', size, event.sender);
  broadcastQuickConversationFont('size', size);
});

ipcMain.on('shell:conversation-font-family', (event, family) => {
  if (!fromSettingsView(event) || (family !== 'serif' && family !== 'sans-serif')) return;
  views.broadcastConversationFont('family', family, event.sender);
  broadcastQuickConversationFont('family', family);
});

// 只接受受管内容视图（应用自身页面）的上报；网页与 chrome 条都没有这个通道。
ipcMain.on('window:surface', (event, color, backdrop, group) => {
  if (!fromContentView(event)) return;
  applySurfaceColor(color, backdrop, group);
});
// 当前主题键 → 壳层记忆（页面 applyTheme 时上报），供下次启动首帧使用；
// 值真的变化时再广播给其余受管视图（标签条 + 内容视图），让挂在后台的视图跟着换色。
ipcMain.on('shell:theme', (event, key) => {
  if (!fromContentView(event) && !fromChrome(event)) return;
  if (typeof key !== 'string' || !THEME_KEYS.has(key)) return;
  const changed = key !== currentThemeKey();
  saveThemeKey(key);
  if (changed) {
    nativeTheme.themeSource = key === 'dark' ? 'dark' : 'light';
    views?.broadcastTheme(key, event.sender);
    broadcastConversationNotificationTheme(key);
  }
});
// preload 在页面脚本执行前同步取首帧主题；主题不是凭据，任一顶层 frame 可读。
ipcMain.on('shell:theme-get', (event) => {
  event.returnValue = fromMainFrame(event) ? currentThemeKey() : '';
});
// astrionShell 桥（设计 §4.2）。身份一律按 sender 返回，页面不得自报。
ipcMain.handle('shell:identity', (event) => (fromContentView(event) ? views.identityFor(event.sender) : null));
ipcMain.on('shell:initial-content-ready', (event) => {
  if (fromContentView(event)) markStartupContentReady(event.sender);
});
// 快照由 chrome（500ms 轮询）或任一受管内容视图（命令响应）转交；ViewManager 只接受更高 revision。
ipcMain.on('shell:tabs-forward', (event, state) => {
  if (!fromContentView(event) && !fromChrome(event)) return;
  try {
    const previous = views.snapshot;
    if (views.handleSnapshot(state, event.sender)) {
      nativeBrowser?.navigationChanged(previous, state);
      updateStartupPresentation();
    }
  } catch (err) { console.error('[astrion-desktop] 快照处理失败:', err); }
});
ipcMain.on('shell:sidebar-width', (event, width) => {
  if (!fromChrome(event) || !Number.isFinite(width)) return;
  if (views.setSidebarWidth(Math.round(width * event.sender.getZoomFactor()))) nativeBrowser?.resize();
});
ipcMain.on('shell:conversation-layout-report', (event, layout) => {
  if (fromContentView(event)) views.reportConversationLayout(event.sender, layout);
});
ipcMain.on('shell:sidebar-layout-ready', (event) => {
  if (fromChrome(event)) views.sendConversationLayout();
});
ipcMain.on('shell:chrome-overlay', (event, raised) => {
  if (fromChrome(event) && typeof raised === 'boolean') views.setChromeOverlay(raised);
});
ipcMain.handle('shell:browser-panel-states', (event) => fromChrome(event) ? Object.fromEntries(views.browserPanels) : {});
/** 浏览器切换（主侧边栏与内容视图共用）：该对话已有独立浏览器窗口则直接前置（含恢复最小化），
 *  否则切换内嵌面板。tab/view 由调用方按可信 sender / chrome active key 解析；
 *  独立窗口按已验证资料的 owner 精确匹配，isCurrent 拦截异步验证期间的 active/placement 变化。 */
async function toggleBrowserForTab(tab, view, isCurrent, toggleEmbedded) {
  if (!nativeBrowser || !tab) return false;
  const astaPage = tab.kind === 'page' && tab.page_type === 'asta';
  if (!astaPage && tab.kind !== 'conv' && tab.kind !== 'new') return false;
  let focused = false;
  try {
    focused = await nativeBrowser.focusPopoutForTab(tab, view, isCurrent);
  } catch (err) {
    console.error('[astrion-desktop] 前置浏览器独立窗口失败:', err);
  }
  if (focused) return true;
  if (!isCurrent()) return false;
  return toggleEmbedded();
}
ipcMain.on('shell:browser-panel-toggle', (event, key) => {
  if (!views || !nativeBrowser) return;
  if (fromChrome(event)) {
    if (typeof key !== 'string') return;
    const entry = views.getActiveEntry();
    if (!entry || entry.key !== key) return;
    const tab = views.tabForKey(key);
    const scope = popoutScopeId(tab);
    void toggleBrowserForTab(tab, entry.view, () => {
      return views?.getActiveEntry() === entry && entry.placement === 'main'
        && popoutScopeId(views.tabForKey(key)) === scope;
    }, () => views.toggleBrowserPanel(key)).catch((err) => console.error('[astrion-desktop] 浏览器切换失败:', err));
    return;
  }
  if (!fromContentView(event)) return;
  // 内容视图只认 sender 自身：忽略页面自报的 key，按受管视图与快照确定对话；
  // 该入口只服务独立对话窗口里的视图（主窗口已有侧栏入口），归属不符一律不动。
  const entry = views.entryForContents(event.sender);
  if (!entry || entry.placement !== 'detached' || views.detachedWindowOf(entry.key) !== entry.window) return;
  const tab = views.tabForKey(entry.key);
  const scope = popoutScopeId(tab);
  void toggleBrowserForTab(tab, entry.view, () => {
    return views?.entryForContents(event.sender) === entry && entry.placement === 'detached'
      && views.detachedWindowOf(entry.key) === entry.window
      && popoutScopeId(views.tabForKey(entry.key)) === scope;
  }, () => views.toggleBrowserPanelFrom(event.sender)).catch((err) => console.error('[astrion-desktop] 浏览器切换失败:', err));
});
ipcMain.on('shell:browser-panel-ready', (event) => {
  if (fromContentView(event)) views.browserPanelReady(event.sender);
});
ipcMain.on('shell:browser-panel-report', (event, open) => {
  if (fromContentView(event) && typeof open === 'boolean') views.reportBrowserPanel(event.sender, open);
});
// 乐观切换：仅 chrome 标签条可用。
ipcMain.on('shell:show', (event, key, requestId) => {
  if (!fromChrome(event) || typeof requestId !== 'string' || !requestId) return;
  try { views.show(key, requestId); } catch (err) { console.error('[astrion-desktop] show 失败:', err); }
});
ipcMain.on('shell:settle-show', (event, requestId) => {
  if (fromChrome(event) && typeof requestId === 'string') views.settleShow(requestId);
});
ipcMain.on('shell:focus-main', (event) => {
  if (!fromContentView(event)) return;
  focusMainWindow();
});
// 拖出：chrome 决定要拖出时发 drop；壳层建窗迁入视图后经 'shell:request-detach' 请 chrome 发 detach 命令。
ipcMain.on('shell:drag-tab', (event, payload) => {
  if (!fromChrome(event) || !payload || typeof payload !== 'object') return;
  try { views.dragTab(payload); } catch (err) { console.error('[astrion-desktop] 拖拽消息处理失败:', err); }
});
// 拖出前的显示器信息：标签条靠近屏幕上沿时据此计算向上拖出的余量（window.screen 在 macOS 菜单栏/叠放屏下不可靠）。
ipcMain.handle('shell:drag-info', (event) => {
  if (!fromChrome(event)) return null;
  return { displays: screen.getAllDisplays().map(({ bounds }) => ({ x: bounds.x, y: bounds.y, width: bounds.width, height: bounds.height })) };
});
// 页面（open/workspace 返回 focus:"detached"）请求前置持有某标签的窗口。
ipcMain.on('shell:focus-tab', (event, key) => {
  if ((!fromContentView(event) && !fromChrome(event)) || typeof key !== 'string') return;
  try { views.focusTab(key); } catch (err) { console.error('[astrion-desktop] focusTab 失败:', err); }
});

// The existing open command resolves the tab at click time. Use its current window
// rather than the placement from when the notification was displayed.
ipcMain.on('shell:notification-focus-tab', (event, key) => {
  if (!fromChrome(event) || typeof key !== 'string' || isUpdaterInstalling()) return;
  try {
    if (views.detachedWindowOf(key) && views.focusTab(key)) return;
    if (views.activeKey === key || views.focusTab(key)) focusMainWindow();
  } catch (error) {
    console.error('[astrion-desktop] Notification focus:', error);
  }
});

export const conversationNotificationWindows = {
  focusedWindow() {
    const focused = BaseWindow.getFocusedWindow();
    if (!focused) return { kind: 'external' };
    for (const [key, window] of views?.detachedWindows || []) {
      if (window !== focused) continue;
      const tab = views.snapshot?.tabs.find((row) => row.key === key);
      return { kind: 'detached', conversationKey: tab ? conversationKey(tab) : null };
    }
    return { kind: 'astrion' };
  },
  targetWindow(row) {
    const tab = views?.snapshot?.tabs.find((candidate) =>
      candidate.kind === 'conv' && conversationKey(candidate) === conversationKey(row));
    return (tab && views.detachedWindowOf(tab.key)) || mainWindow;
  },
  openConversation(row) {
    if (isUpdaterInstalling()) return;
    views?.sendChrome('shell:notification-open', {
      conversationId: row.conversation_id,
      conversationKind: row.conversation_kind,
      workspaceId: row.workspace_id,
      title: row.title,
    });
  },
};

let pendingMainRoute = null;

export function setMainWindowBackend(port) {
  backendPort = port;
  if (pendingMainRoute !== null) {
    const route = pendingMainRoute;
    pendingMainRoute = null;
    focusMainWindow(route);
  }
}

/** 主窗口当前显示的内容视图（取代旧 getMainView）。 */
export function getActiveView() {
  return views?.getActiveView() || null;
}

/** webContents 是否是受管内容视图（快捷入口可信判定等）。 */
export function isManagedView(webContents) {
  return !!views && views.isManagedView(webContents);
}

export function focusMainWindow(route = '') {
  // 安装更新期间不再建窗、不再显示：此刻应用正在退出，窗口期要让给 ShipIt；
  // Dock 点击（activate）/ 快捷对话的「打开桌面端」如果在这里把窗口拉回来，
  // ShipIt 就会判定仍有实例在运行并放弃本次安装。
  if (isUpdaterInstalling()) return;
  const target = ['/settings/quick-chat', '/schedules', '/asta'].includes(route) ? route : '';
  if (!backendPort) {
    if (target || pendingMainRoute === null) pendingMainRoute = target;
    if (!startupView?.loaded) return;
  } else if (!views) {
    createMainWindow(backendPort, target || '/');
  } else if (target) {
    views.requestPage(target);
  }
  if (startupView && !startupView.loaded) return;
  if (mainWindow.isMinimized()) mainWindow.restore();
  views?.showDetached();
  mainWindow.show();
  mainWindow.focus();
}

const isLoopbackHost = (host) => host === '127.0.0.1' || host === 'localhost' || host === '::1' || host === '[::1]';

function openInSystemBrowser(url) {
  shell.openExternal(url).catch((err) => {
    console.error('[astrion-desktop] 打开系统浏览器失败:', err);
  });
}

/** 视图导航守卫：回环放行，其余 http(s) 转系统浏览器。 */
function installNavigationGuards(view) {
  view.webContents.on('will-navigate', (event, url) => {
    let parsed;
    try {
      parsed = new URL(url);
    } catch {
      return; // 解析失败放行（about:blank / data: 等）
    }
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return;
    if (isLoopbackHost(parsed.hostname)) return;
    event.preventDefault();
    openInSystemBrowser(url);
  });
  // window.open / target=_blank：一律不开新窗口，http(s) 转系统浏览器
  view.webContents.setWindowOpenHandler(({ url }) => {
    try {
      const parsed = new URL(url);
      if (parsed.protocol === 'http:' || parsed.protocol === 'https:') {
        openInSystemBrowser(url);
      }
    } catch {
      /* 非 URL 忽略 */
    }
    return { action: 'deny' };
  });
}

/** 布局：chrome 条钉顶部，内容视图占剩余区域（几何见 views/layout.js）。 */
function layoutViews() {
  if (!mainWindow || mainWindow.isDestroyed()) return;
  views?.layout();
  nativeBrowser?.resize();
  startupView?.layout();
}

function finishStartup() {
  const startup = startupView;
  if (!startup) return;
  startupView = null;
  clearTimeout(startupDeadline);
  startupDeadline = null;
  startup.dispose();
  if (!startup.loaded && views && !mainWindow.isDestroyed()) mainWindow.show();
}

function updateStartupPresentation() {
  if (!startupView || !views || mainWindow.isDestroyed()) return;
  const active = views.getActiveView();
  if (active ? readyStartupContents.has(active.webContents) : views.snapshot && !views.snapshot.active_key) {
    finishStartup();
  } else {
    startupView.raise();
  }
}

function markStartupContentReady(contents) {
  if (!startupView || contents.isDestroyed()) return;
  readyStartupContents.add(contents);
  updateStartupPresentation();
}

export function showStartupWindow(staticRoot) {
  if (mainWindow || isUpdaterInstalling()) return;
  const window = allocateMainWindow();
  const startup = createStartupView(window, staticRoot, currentThemeKey() || 'classic', surfaceColor);
  startupView = startup;
  void startup.ready.then(() => {
    if (startupView !== startup) return;
    startup.loaded = true;
    if (BaseWindow.getFocusedWindow()) window.showInactive();
    else window.show();
  }).catch(error => {
    if (startupView !== startup) return;
    console.warn('[astrion-desktop] 无法显示启动页:', error.message);
    finishStartup();
  });
}

function allocateMainWindow() {
  nativeTheme.themeSource = currentThemeKey() === 'dark' ? 'dark' : 'light';
  const colors = loadSurfaceColors();
  surfaceColor = colors.color;
  groupColor = colors.group || surfaceColor;
  backdropColor = colors.backdrop;
  const { workArea } = screen.getDisplayNearestPoint(screen.getCursorScreenPoint());
  mainWindow = new BaseWindow({
    show: false,
    title: 'Astrion',
    backgroundColor: backdropColor,
    ...initialMainWindowBounds(workArea),
    // macOS：隐藏标题栏、红绿灯悬浮于 chrome 条上（替代 Tauri Overlay + objc2 手动定位）
    ...windowChromeOptions()
  });
  // 主内容的左侧圆角露出窗口根 View，与常驻侧栏使用同一个主题色。
  mainWindow.contentView.setBackgroundColor(backdropColor);
  bindMainWindowLifecycle();
  return mainWindow;
}

export function createMainWindow(port, route = '/') {
  backendPort = port;
  const origin = `http://127.0.0.1:${port}`;
  const chromeUrl = `${origin}/chrome`;
  const existingWindow = mainWindow && !mainWindow.isDestroyed();
  if (!existingWindow) allocateMainWindow();
  if (views) return mainWindow;

  const baseWebPreferences = {
    contextIsolation: true,
    sandbox: true,
    nodeIntegration: false,
    spellcheck: true
  };

  chromeView = new WebContentsView({
    webPreferences: {
      ...baseWebPreferences,
      preload: path.join(__dirname, 'preload-chrome.cjs')
    }
  });
  chromeView.setBackgroundColor('#00000000');
  mainWindow.contentView.addChildView(chromeView);

  // 内容视图工厂：每个标签一个视图，默认 backgroundThrottling（隐藏视图自动降频，P0 实测 1Hz）。
  const createView = ({ url }) => {
    const view = new WebContentsView({
      webPreferences: {
        ...baseWebPreferences,
        preload: path.join(__dirname, 'preload-view.cjs')
      }
    });
    view.setBackgroundColor('#00000000');
    installNavigationGuards(view);
    // 窗口标题 = 页面 document.title（独立对话窗口用）。
    const contents = view.webContents;
    contents.on('page-title-updated', (_event, title) => { views?.titleChanged(contents, title); });
    if (startupView) contents.on('did-finish-load', () => {
      if (new URL(contents.getURL()).pathname === '/login') markStartupContentReady(contents);
    });
    void contents.loadURL(url).catch(error => {
      if (error.code !== 'ERR_ABORTED') markStartupContentReady(contents);
    });
    return view;
  };
  views = new ViewManager({
    origin,
    window: mainWindow,
    chromeView,
    contentSurface: new MainContentSurface(new View(), surfaceColor, groupColor),
    createView,
    getCursor: () => screen.getCursorScreenPoint(),
    // quitAndInstall 先关窗口、后发 before-quit，故两者都要判断。
    isQuitting: () => appQuitting || isUpdaterInstalling(),
    createDetachedWindow: ({ key, point, offset, focus }, callbacks) => createDetachedWindow({
      key, point, offset, focus,
      occupied: [...views.detachedWindows.values()].filter((row) => !row.isDestroyed()).map((row) => row.getBounds()),
      colors: { surface: surfaceColor, chrome: nativeBrowser?.chromeColor || surfaceColor, text: nativeBrowser?.textColor || '' }
    }, callbacks),
    loadRecency,
    saveRecency,
    hooks: {
      onViewHidden: (entry) => cancelSpeech(entry.view.webContents),
      onViewCreated: (entry) => { nativeBrowser?.addViewHost(entry.view, entry.window); },
      onViewDestroyed: (entry) => { nativeBrowser?.removeViewHost(entry.view); },
      onPresentationChanged: () => {
        nativeBrowser?.layout();
        updateStartupPresentation();
      },
      onViewMoved: (entry, window) => { nativeBrowser?.viewMoved(entry.view, window); },
      onViewResized: (entry) => { nativeBrowser?.resize(nativeBrowser.viewHosts.get(entry.view)); }
    }
  });
  if (desktopSupported()) nativeBrowser = new NativeBrowser(mainWindow, origin, views);
  layoutViews();

  installNavigationGuards(chromeView);
  const chromeContents = chromeView.webContents;
  chromeContents.on('will-navigate', (event, url) => {
    const target = new URL(url);
    if (target.origin !== origin || !['/login', '/logout'].includes(target.pathname)) return;
    event.preventDefault();
    const manager = views;
    const loginView = manager?.beginLogin(target.pathname + target.search);
    if (!loginView) return;
    const resume = () => {
      if (views !== manager || chromeContents.isDestroyed()) return;
      void chromeContents.loadURL(chromeUrl).catch(() => {}).finally(() => {
        manager.waitingForLogin = false;
      });
    };
    loginView.webContents.once('did-stop-loading', resume);
  });
  const releaseChromeShow = () => views?.settleShow(views.optimistic?.requestId);
  chromeContents.on('did-navigate', releaseChromeShow);
  chromeContents.loadURL(chromeUrl);
  chromeContents.on('render-process-gone', () => {
    releaseChromeShow();
    views?.endDragAsDrop();
    views?.setChromeOverlay(false);
    if (mainWindow && !mainWindow.isDestroyed() && !appQuitting) chromeView?.webContents.reload();
  });
  // 打开特定路由（快捷对话设置）：经 chrome 发 `page` 命令；首个快照前排队。
  if (route && route !== '/') views.requestPage(route);
  if (startupView) {
    startupView.raise();
    // Let Chrome show its recovery UI if the active renderer never reports a frame.
    startupDeadline = setTimeout(finishStartup, 10_000);
  } else if (!existingWindow) {
    mainWindow.show();
  }
  return mainWindow;
}

function bindMainWindowLifecycle() {
  // 主窗口获得焦点：请 chrome 以当前 active 标签发 focus 命令（CrossPet 最近聚焦标签）。
  mainWindow.on('focus', () => {
    const key = views?.activeKey;
    if (key) views.sendChrome('shell:window-focus', { key });
  });
  // 主窗口是 BaseWindow，不在 app 的 browser-window-focus 覆盖范围：单独登记通知焦点清除。
  watchConversationNotificationFocus(mainWindow);
  watchMainWindowWorkArea(mainWindow, screen);
  mainWindow.on('resize', layoutViews);
  mainWindow.on('enter-full-screen', layoutViews);
  mainWindow.on('leave-full-screen', layoutViews);
  mainWindow.on('maximize', layoutViews);
  mainWindow.on('unmaximize', layoutViews);
  for (const event of ['hide', 'minimize']) {
    mainWindow.on(event, () => cancelSpeech(getActiveView()?.webContents));
  }
  mainWindow.on('close', (event) => {
    // 安装更新时必须放行关闭：quitAndInstall() 先关窗口、之后才发 before-quit，
    // 此刻 appQuitting 仍为 false；若这里 preventDefault，应用永远退不出去，
    // ShipIt 等不到「无运行实例」而放弃安装。
    if (!appQuitting && !isUpdaterInstalling()) { event.preventDefault(); mainWindow.hide(); views?.hideDetached(); }
  });

  mainWindow.on('closed', () => {
    finishStartup();
    nativeBrowser?.dispose();
    nativeBrowser = null;
    // BaseWindow does not own WebContentsView lifetimes：内容视图与 chrome 由 ViewManager 逐个关闭。
    // 独立对话窗口随 ViewManager.dispose 一并销毁（placement 已持久化，下次启动恢复）。
    views?.dispose();
    mainWindow = null;
    views = null;
    chromeView = null;
    // 真正退出由应用/托盘菜单发起；意外关窗也保留后台调度。
  });
}

export function desktopWindowState() {
  if (!mainWindow || mainWindow.isDestroyed()) throw new Error('window_missing');
  return { maximized: mainWindow.isMaximized() };
}

export function desktopWindowControl(action) {
  if (!mainWindow || mainWindow.isDestroyed()) throw new Error('window_missing');
  switch (action) {
    case 'minimize': mainWindow.minimize(); break;
    case 'maximize-toggle':
      if (mainWindow.isMaximized()) mainWindow.unmaximize(); else mainWindow.maximize();
      break;
    case 'close': mainWindow.close(); break;
    default: throw new Error('invalid_window_action');
  }
  return { success: true };
}
