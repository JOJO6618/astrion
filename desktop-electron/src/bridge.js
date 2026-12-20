// 桌面控制桥在 127.0.0.1 提供 HTTP 服务，供 Rust Host 代理调用。
// 更新端点与 backend-rust/src/desktop_bridge/ 配合使用。
//   GET  /version           应用版本
//   POST /update/install    触发检查 → 下载 → 安装 → 重启（无感更新）
//   GET  /update/progress   查询更新进度（前端经后端代理轮询）
//   POST /window/drag       Electron 下窗口拖拽走 app-region CSS，此端点兼容空操作
//   POST /browser/call      AI 浏览器操作（macOS 内置浏览器），必须带 X-Astrion-Browser-Token
//   POST /browser/cancel    中断某次浏览器调用的等待（已送达网页的输入不可撤销）
// 标签导航由后端 /api/conversation-tabs/commands 管理，不经原生控制桥。
// 仅绑定 loopback；更新类端点不鉴权。浏览器端点能操作已登录网站，
// 校验桌面壳启动后端时经环境变量下发的随机 token。

import http from 'node:http';
import { app, autoUpdater as nativeAutoUpdater, dialog } from 'electron';
import { shutdownBackend } from './backend.js';
import { createUpdateInstaller } from './updater-install.js';
import { createWindowsUpdateInstaller } from './updater-install-windows.js';
import { desktopWindowControl, desktopWindowState } from './window.js';
import { createUpdaterLogger } from './updater-log.js';
import { migrationPageHtml } from './migration-window.js';
import { applyRunDataRoot, dismissRunDataError, getMigrationProgress, getRunDataInfo } from './rundata.js';
import { createRunDataRestart } from './rundata-restart.js';
import { handleBrowserRequest, setBrowserToken } from './browser/ai/endpoint.js';
import { checkUpdatePolicy, currentUpdatePolicy, desktopUpdateIdentity, openPolicyDownload } from './update-policy.js';
import { authorizeUpdatePolicyWindow, serveUpdatePolicyPage } from './update-policy-window.js';

/** 更新状态机（字符串与 Tauri 版一致，后端/前端按此渲染） */
const UpdateState = {
  Idle: 'idle',
  Checking: 'checking',
  Downloading: 'downloading',
  Installing: 'installing',
  Restarting: 'restarting',
  NoUpdate: 'no_update',
  Error: 'error'
};

const progress = {
  state: UpdateState.Idle,
  downloaded: 0,
  total: null,
  error: null
};

let installRunning = false;
let autoUpdater = null;
let updateInstaller = null;
const logUpdate = createUpdaterLogger(app);

function setProgress(state, error = null) {
  progress.state = state;
  progress.error = error;
  if (state === UpdateState.Checking) {
    progress.downloaded = 0;
    progress.total = null;
  }
}

function setInstallError(error) {
  setProgress(UpdateState.Error, String(error?.message || error));
  installRunning = false;
}

/** 惰性加载 electron-updater（仅打包环境可用；dev 下更新不可用）。 */
async function getAutoUpdater() {
  if (autoUpdater) return autoUpdater;
  const mod = await import('electron-updater');
  // electron-updater 是纯 CJS 包（out/main.js，无 ESM 入口）：Node 的 ESM 互操作
  // 只把 module.exports 挂在 default 上，命名导出拿不到（实测 6.8.9 的
  // mod.autoUpdater === undefined），必须从 default 取。两种形状都兼容，
  // 取不到时明确报错——否则后续 autoDownload 赋值会抛出误导性的
  // "Cannot set properties of undefined"，掩盖真实原因。
  const resolved = mod?.autoUpdater ?? mod?.default?.autoUpdater;
  if (!resolved) {
    throw new Error('electron-updater: autoUpdater export not found (module shape changed?)');
  }
  autoUpdater = resolved;
  const identity = desktopUpdateIdentity();
  autoUpdater.requestHeaders = {
    ...autoUpdater.requestHeaders,
    'X-Astrion-Version': identity.version,
    'X-Astrion-Build-Id': identity.build_id,
    'X-Astrion-Platform': identity.platform,
    'X-Astrion-Arch': identity.arch,
  };
  autoUpdater.autoDownload = true;
  autoUpdater.autoInstallOnAppQuit = false;
  autoUpdater.autoRunAppAfterInstall = true;
  const createInstaller = process.platform === 'win32' ? createWindowsUpdateInstaller : createUpdateInstaller;
  updateInstaller = createInstaller({
    updater: autoUpdater,
    nativeUpdater: nativeAutoUpdater,
    app,
    stopBackend: shutdownBackend,
    onState: setProgress,
    onError: setInstallError,
    log: logUpdate
  });
  autoUpdater.on('update-not-available', () => {
    logUpdate('update-not-available');
    setProgress(UpdateState.NoUpdate);
    installRunning = false;
  });
  autoUpdater.on('download-progress', (p) => {
    progress.state = UpdateState.Downloading;
    progress.downloaded = p.transferred ?? 0;
    progress.total = p.total ?? null;
  });
  autoUpdater.on('update-downloaded', (event) => {
    logUpdate('zip-downloaded', { targetVersion: event?.version });
    updateInstaller.prepare();
  });
  autoUpdater.on('error', (err) => updateInstaller.fail(err));
  return autoUpdater;
}

async function tryStartInstall(isPackaged) {
  if (installRunning) {
    const err = new Error('already_running');
    err.statusCode = 409;
    throw err;
  }
  if (!isPackaged) {
    const err = new Error('dev_mode');
    err.statusCode = 409;
    throw err;
  }
  installRunning = true;
  setProgress(UpdateState.Checking);
  let updater;
  try {
    const policy = await checkUpdatePolicy({ force: true });
    if (policy.delivery === 'manual') {
      const error = new Error('manual_update_required');
      error.statusCode = 409;
      throw error;
    }
    updater = await getAutoUpdater();
    updateInstaller.assertCanStart();
    logUpdate('update-check-start');
    // HTTP 立即返回 202；后续状态由 ZIP 下载、原生准备与安装退出事件接管。
    updater.checkForUpdates().catch((err) => updateInstaller.fail(err));
  } catch (err) {
    logUpdate('update-check-failed', { error: String(err?.message || err) });
    setInstallError(err);
    throw err;
  }
}

/**
 * 启动控制桥。
 * @param {{version: string, isPackaged: boolean, getMigrationProgress: Function, onMigrationContinue: Function}} ctx
 * @returns {Promise<number>} 实际监听端口
 */
export function startBridge(ctx) {
  setBrowserToken(ctx.browserToken);
  const restartRunData = createRunDataRestart({
    app,
    stopBackend: shutdownBackend,
    onFailure: error => {
      console.error('[astrion-desktop] 运行数据重启失败:', error);
      dialog.showErrorBox('无法安全重启 Astrion', '请先完全退出 Astrion，再重新打开。若仍有 Astrion 后端进程，请等它退出后重试。');
    },
  });
  const server = http.createServer((req, res) => {
    const send = (status, obj) => {
      const body = JSON.stringify(obj);
      res.writeHead(status, { 'Content-Type': 'application/json; charset=utf-8', 'Cache-Control': 'no-store' });
      res.end(body);
    };
    const url = new URL(req.url || '/', 'http://127.0.0.1');
    const { pathname } = url;

    try { if (serveUpdatePolicyPage(req, res, pathname)) return; }
    catch { send(500, { error: 'update_page_unavailable' }); return; }
    if (req.method === 'GET' && pathname === '/update/policy') {
      checkUpdatePolicy({ force: url.searchParams.get('force') === '1' })
        .then(policy => send(200, { policy, identity: desktopUpdateIdentity() }))
        .catch(() => send(503, { error: 'policy_unavailable' }));
      return;
    }
    if (req.method === 'GET' && pathname === '/update/policy/status') {
      send(200, { policy: currentUpdatePolicy(), identity: desktopUpdateIdentity() });
      return;
    }
    if (req.method === 'POST' && ['/update/policy/download', '/update/policy/quit'].includes(pathname)) {
      if (!authorizeUpdatePolicyWindow(req)) { send(403, { error: 'forbidden' }); return; }
      if (pathname.endsWith('/download')) {
        openPolicyDownload().then(() => send(200, { success: true })).catch(() => send(400, { error: 'download_unavailable' }));
      } else {
        send(200, { success: true });
        setTimeout(() => app.quit(), 100);
      }
      return;
    }
    if (req.method === 'GET' && pathname === '/version') {
      send(200, { version: ctx.version });
      return;
    }
    if (req.method === 'POST' && pathname === '/update/install') {
      tryStartInstall(ctx.isPackaged)
        .then(() => send(202, { started: true }))
        .catch((err) => send(err.statusCode || 409, { started: false, error: String(err.message || err) }));
      return;
    }
    if (req.method === 'GET' && pathname === '/update/progress') {
      send(200, {
        state: progress.state,
        downloaded: progress.downloaded,
        total: progress.total,
        error: progress.error
      });
      return;
    }
    if (req.method === 'POST' && pathname === '/window/drag') {
      // Electron 下窗口拖拽由 chrome 条的 -webkit-app-region: drag 原生处理，
      // 此端点仅为兼容旧前端调用保留（空操作成功）
      send(200, { started: true });
      return;
    }
    if (req.method === 'GET' && pathname === '/window/state') {
      try { send(200, { success: true, ...desktopWindowState() }); }
      catch (error) { send(409, { success: false, error: error.message }); }
      return;
    }
    if (req.method === 'POST' && pathname === '/window/control') {
      let body = '';
      req.on('data', chunk => { body += chunk; if (body.length > 4096) req.destroy(); });
      req.on('end', () => {
        try { send(200, desktopWindowControl(JSON.parse(body || '{}').action)); }
        catch (error) { send(400, { success: false, error: error.message }); }
      });
      return;
    }
    if (req.method === 'GET' && pathname === '/rundata/info') {
      getRunDataInfo()
        .then((info) => send(200, info))
        .catch((err) => send(500, { success: false, error: String(err?.message || err) }));
      return;
    }
    if (req.method === 'GET' && pathname === '/rundata/migration') {
      res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store' });
      res.end(migrationPageHtml);
      return;
    }
    if (req.method === 'GET' && pathname === '/rundata/migration/progress') {
      send(200, getMigrationProgress());
      return;
    }
    if (req.method === 'POST' && pathname === '/rundata/migration/continue') {
      send(202, { accepted: true });
      setTimeout(() => ctx.onMigrationContinue?.(), 150);
      return;
    }
    if (req.method === 'POST' && pathname === '/rundata/choose') {
      dialog
        .showOpenDialog({ properties: ['openDirectory', 'createDirectory'] })
        .then((result) => send(200, { success: true, canceled: result.canceled, path: result.filePaths[0] || '' }))
        .catch((err) => send(500, { success: false, error: String(err?.message || err) }));
      return;
    }
    if (req.method === 'POST' && ['/rundata/apply', '/rundata/dismiss-error'].includes(pathname)) {
      const action = pathname === '/rundata/apply' ? applyRunDataRoot : dismissRunDataError;
      let body = '';
      req.on('data', (chunk) => {
        body += chunk;
        if (body.length > 64 * 1024) req.destroy();
      });
      req.on('end', () => {
        let payload;
        try {
          payload = JSON.parse(body || '{}');
        } catch {
          send(400, { success: false, error: 'invalid_json' });
          return;
        }
        action(payload)
          .then((result) => send(200, result))
          .catch((err) => send(400, { success: false, error: String(err?.message || err) }));
      });
      return;
    }
    if (req.method === 'POST' && [
      '/browser/call', '/browser/cancel', '/browser/release', '/browser/computer/probe',
      '/browser/computer/call', '/browser/computer/cancel', '/browser/computer/release'
    ].includes(pathname)) {
      req.setEncoding('utf8');
      let body = '';
      let tooLarge = false;
      req.on('data', (chunk) => {
        body += chunk;
        if (body.length > 2 * 1024 * 1024) { tooLarge = true; req.destroy(); }
      });
      req.on('end', () => {
        if (tooLarge) return;
        let payload;
        try {
          payload = JSON.parse(body || '{}');
        } catch {
          send(400, { success: false, error: 'invalid_json' });
          return;
        }
        handleBrowserRequest(pathname, req.headers, payload)
          .then(([status, result]) => send(status, result))
          .catch((err) => send(500, { success: false, error: String(err?.message || err) }));
      });
      return;
    }
    if (req.method === 'POST' && pathname === '/rundata/restart') {
      send(202, { success: true, restarting: true });
      restartRunData();
      return;
    }
    send(404, { error: 'not_found' });
  });

  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const address = server.address();
      resolve(typeof address === 'object' && address ? address.port : 0);
    });
  });
}
