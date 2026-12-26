import { EventEmitter } from 'node:events';
import { randomUUID } from 'node:crypto';
import dns from 'node:dns/promises';
import fs from 'node:fs/promises';
import path from 'node:path';
import net from 'node:net';
import os from 'node:os';
import { BrowserAI } from '../../desktop-electron/src/browser/ai/controller.js';
import {
  createStagedDownload,
  publishStagedDownload
} from '../../desktop-electron/src/browser/downloadDestination.js';

const SIZE = { width: 1280, height: 800 };
const EVENTS = [
  'Page.javascriptDialogOpening',
  'Page.javascriptDialogClosed',
  'Page.fileChooserOpened',
  'Page.frameNavigated',
  'Network.requestWillBeSent',
  'Network.responseReceived',
  'Network.loadingFinished',
  'Network.loadingFailed',
  'Input.dragIntercepted'
];

function restrictedAddress(address) {
  const a = address.toLowerCase().replace(/^\[|\]$/g, '');
  if (a.startsWith('::ffff:')) {
    const mapped = a.slice(7);
    return net.isIPv4(mapped) ? restrictedAddress(mapped) : /^(a9fe:|6464:64c8$)/.test(mapped);
  }
  if (net.isIP(a) === 4) return a.startsWith('169.254.') || a === '100.100.100.200';
  return a === 'fd00:ec2::254' || /^fe[89ab][0-9a-f]:/.test(a);
}
function localAddress(address) {
  const a = address.toLowerCase().replace(/^\[|\]$/g, '');
  if (a.startsWith('::ffff:')) return localAddress(a.slice(7));
  if (a === '::1' || a === '::' || a.startsWith('127.') || a === '0.0.0.0') return true;
  return Object.values(os.networkInterfaces())
    .flat()
    .some((row) => row && row.address.toLowerCase().split('%')[0] === a.split('%')[0]);
}
async function permitted(url, hostPort) {
  let parsed;
  try {
    parsed = new URL(url);
  } catch {
    return false;
  }
  if (parsed.protocol === 'about:') return parsed.href === 'about:blank';
  if (
    !['http:', 'https:', 'ws:', 'wss:'].includes(parsed.protocol) ||
    parsed.username ||
    parsed.password
  )
    return false;
  const host = parsed.hostname
    .toLowerCase()
    .replace(/^\[|\]$/g, '')
    .replace(/\.$/, '');
  if (
    host === 'invalid' ||
    host.endsWith('.invalid') ||
    host === 'metadata.google.internal' ||
    restrictedAddress(host)
  )
    return false;
  const port = Number(parsed.port || (['https:', 'wss:'].includes(parsed.protocol) ? 443 : 80));
  let addresses;
  try {
    addresses = net.isIP(host)
      ? [host]
      : (await dns.lookup(host, { all: true })).map((x) => x.address);
  } catch {
    return false;
  }
  if (!addresses.length || addresses.some(restrictedAddress)) return false;
  return !(
    hostPort &&
    port === Number(hostPort) &&
    (host === 'localhost' || addresses.some(localAddress))
  );
}

class DebuggerBridge extends EventEmitter {
  constructor(session) {
    super();
    this.session = session;
    this.attached = false;
    for (const method of EVENTS)
      session.on(method, (params) => {
        if (this.attached) this.emit('message', {}, method, params);
      });
  }
  isAttached() {
    return this.attached;
  }
  attach() {
    if (this.attached) throw new Error('debugger already attached');
    this.attached = true;
  }
  detach() {
    this.attached = false;
    this.emit('detach');
  }
  sendCommand(method, params) {
    return this.session.send(method, params);
  }
}

export async function createManager({
  chromium,
  executablePath,
  profileDir,
  credentials,
  files,
  hostPort
}) {
  if (!chromium || !executablePath || !profileDir || !credentials || !files)
    throw new Error('missing browser manager dependencies');
  const context = await chromium.launchPersistentContext(profileDir, {
    executablePath,
    headless: true,
    chromiumSandbox: true,
    viewport: SIZE,
    acceptDownloads: true,
    serviceWorkers: 'block',
    args: [
      '--disable-features=PasswordManagerOnboarding,AutofillServerCommunication',
      '--disable-save-password-bubble'
    ]
  });
  const tabs = new Map(),
    initializing = new WeakMap(),
    downloads = [],
    activeDownloads = new Map();
  let closed = false,
    creating = 0;
  const profile = { searchEngine: () => 'google' };
  const manager = {
    tabs,
    credentials,
    context,
    isClosed: () => closed,
    ensureProfile: () => profile,
    hasDownload: (owner) => [...activeDownloads.values()].some((item) => item.owner === owner),
    follow() {},
    send() {},
    boundsFor: () => SIZE,
    profileFeatures: () => ({
      downloadInfo: (row) => ({
        ...row,
        total: row.total || null,
        bytesPerSecond: null,
        estimatedCompletionAt: null,
        completedAt: row.completedAt || null
      }),
      modelDownloads: (owner, id) =>
        downloads
          .filter((row) => row.owner === owner && (!id || row.id === id))
          .slice(0, id ? undefined : 10)
          .map((row) => ({
            ...row,
            total: row.total || null,
            bytesPerSecond: null,
            estimatedCompletionAt: null,
            completedAt: row.completedAt || null
          }))
    })
  };
  manager.ai = new BrowserAI(manager);
  const finishTab = (tab) => {
    if (!tabs.has(tab.id)) return;
    manager.ai.release(tab);
    try {
      credentials.remove(tab);
    } finally {
      try {
        files.remove(tab);
      } finally {
        tabs.delete(tab.id);
      }
    }
    tab.view.webContents.emit('destroyed');
  };
  async function register(page, owner, opener) {
    if (initializing.has(page)) return initializing.get(page);
    const promise = (async () => {
      const session = await context.newCDPSession(page);
      const dbg = new DebuggerBridge(session),
        wc = new EventEmitter();
      const tab = {
        id: randomUUID(),
        owner,
        profile,
        page,
        remote: true,
        openingDownload: opener?.aiDownload || opener?.openingDownload
      };
      Object.assign(wc, {
        debugger: dbg,
        isDestroyed: () => page.isClosed(),
        getURL: () => files.original(tab, page.url()),
        getTitle: () => tab.title || '',
        isLoading: () => !!tab.loading,
        isLoadingMainFrame: () => !!tab.loading,
        getZoomFactor: () => 1,
        incrementCapturerCount() {},
        decrementCapturerCount() {},
        setBackgroundThrottling() {},
        loadURL: (url) => load(tab, url),
        reload: () => navigate(tab, () => page.reload({ waitUntil: 'commit' })),
        capturePage: async (rect) => {
          const buffer = await page.screenshot(rect ? { clip: rect } : {});
          return { isEmpty: () => !buffer.length, toPNG: () => buffer };
        },
        navigationHistory: {
          canGoBack: () => tab.historyIndex > 0,
          canGoForward: () => tab.historyIndex < tab.history.length - 1,
          goBack: () => traverse(-1),
          goForward: () => traverse(1)
        }
      });
      tab.view = {
        webContents: wc,
        getBounds: () => ({ x: 0, y: 0, ...SIZE }),
        setBounds() {},
        getVisible: () => true
      };
      tab.history = [];
      tab.historyIndex = -1;
      function traverse(offset) {
        tab.historyNavigation = tab.historyIndex + offset;
        return navigate(tab, () =>
          offset < 0
            ? page.goBack({ waitUntil: 'commit' })
            : page.goForward({ waitUntil: 'commit' })
        ).finally(() => {
          tab.historyNavigation = undefined;
        });
      }
      tabs.set(tab.id, tab);
      page.on('close', () => finishTab(tab));
      // A listener prevents Playwright from automatically dismissing dialogs.
      page.on('dialog', () => {});
      page.on('crash', () => {
        tab.error = '页面进程崩溃';
        void page.close().catch(() => finishTab(tab));
      });
      page.on('console', (msg) =>
        wc.emit('console-message', {
          level: msg.type(),
          message: msg.text(),
          sourceId: msg.location().url,
          lineNumber: msg.location().lineNumber
        })
      );
      page.on('framenavigated', (frame) => {
        if (frame !== page.mainFrame()) return;
        const url = page.url(),
          previous = tab.history[tab.historyIndex];
        if (url !== previous) {
          const index = tab.historyNavigation;
          if (Number.isInteger(index) && tab.history[index] === url) tab.historyIndex = index;
          else {
            tab.history = tab.history.slice(0, tab.historyIndex + 1);
            tab.history.push(url);
            tab.historyIndex++;
          }
        }
        void page
          .title()
          .then((title) => {
            tab.title = title;
          })
          .catch(() => {});
        wc.emit('did-navigate-in-page', {}, files.original(tab, url), true);
      });
      page.on('load', () => {
        tab.loading = false;
        wc.emit('did-stop-loading');
      });
      page.on('download', (item) => void recordDownload(tab, item));
      await files.attach(tab, page);
      await credentials.attach(tab, page);
      return tab;
    })();
    initializing.set(page, promise);
    try {
      return await promise;
    } catch (error) {
      await page.close().catch(() => {});
      throw error;
    }
  }
  async function recordDownload(tab, item) {
    const call = [tab.aiDownload, tab.openingDownload].find((x) => x && Date.now() < x.until);
    if (!call || call.denied || !call.dir || closed) {
      if (call?.denied) call.deniedCount = (call.deniedCount || 0) + 1;
      await item.cancel().catch(() => {});
      return;
    }
    const name =
      path.basename(item.suggestedFilename()).replace(/[\x00-\x1f/\\]/g, '_') || 'download';
    const row = {
      id: randomUUID(),
      owner: tab.owner,
      name,
      path: null,
      url: item.url(),
      received: 0,
      total: null,
      state: 'progressing',
      at: Date.now()
    };
    call.items.push(row);
    downloads.unshift(row);
    activeDownloads.set(row.id, { item, owner: tab.owner });
    if (downloads.length > 256) downloads.length = 256;
    let staged;
    try {
      await fs.mkdir(call.dir, { recursive: true, mode: 0o700 });
      if ((await fs.realpath(call.dir)) !== path.resolve(call.dir))
        throw new Error('unsafe download directory');
      staged = createStagedDownload(call.dir, name);
      await item.saveAs(staged.file);
      const failure = await item.failure();
      if (failure) throw new Error(failure);
      row.received = (await fs.stat(staged.file)).size;
      row.path = await publishStagedDownload(staged.file, call.dir, name);
      row.name = path.basename(row.path);
      row.state = 'completed';
      row.completedAt = Date.now();
    } catch {
      row.state = 'interrupted';
    } finally {
      activeDownloads.delete(row.id);
      if (staged) await fs.rm(staged.directory, { recursive: true, force: true }).catch(() => {});
    }
  }
  async function navigate(tab, start) {
    tab.loading = true;
    tab.error = '';
    try {
      await start();
    } catch (error) {
      if (!/Download is starting/i.test(String(error))) tab.error = String(error.message || error);
    } finally {
      tab.loading = false;
      tab.view.webContents.emit('did-stop-loading');
    }
  }
  function load(tab, url) {
    return navigate(tab, () => tab.page.goto(files.navigation(tab, url), { waitUntil: 'commit' }));
  }
  await context.route('**/*', async (route) => {
    try {
      if (await files.route(route)) return;
      if (await permitted(route.request().url(), hostPort)) await route.continue();
      else await route.abort('blockedbyclient');
    } catch {
      await route.abort('blockedbyclient').catch(() => {});
    }
  });
  if (typeof context.routeWebSocket !== 'function') {
    await context.close();
    throw new Error('Playwright WebSocket request interception is required');
  }
  await context.routeWebSocket('**/*', (socket) => {
    void (async () => {
      if (await permitted(socket.url(), hostPort)) socket.connectToServer();
      else socket.close({ code: 1008, reason: 'blocked' });
    })().catch(() => socket.close({ code: 1008, reason: 'blocked' }));
  });
  context.on('close', () => {
    closed = true;
    manager.ai.dispose();
    for (const tab of [...tabs.values()]) finishTab(tab);
  });
  context.on('page', (page) => {
    const createdByRegistry = creating > 0;
    void (async () => {
      const openerPage = await page.opener();
      const opener = openerPage && (await initializing.get(openerPage));
      if (!opener && createdByRegistry && !closed) return;
      if (!opener || closed) {
        await page.close().catch(() => {});
        return;
      }
      await register(page, opener.owner, opener);
    })().catch(() => page.close().catch(() => {}));
  });
  // The persistent context's initial blank page is not owned by a conversation.
  await Promise.all(context.pages().map((page) => page.close().catch(() => {})));
  manager.registry = {
    async create(url, { owner } = {}) {
      if (closed || !owner) throw new Error('browser manager closed or owner missing');
      // Context page events also fire for explicitly created pages; reserve ownership first.
      let page;
      creating++;
      try {
        page = await context.newPage();
      } finally {
        creating--;
      }
      const tab = await register(page, owner);
      if (url && url !== 'about:blank') await load(tab, url);
      return tab;
    },
    load,
    async close(tab) {
      await tab.page.close().catch(() => {});
      finishTab(tab);
    }
  };
  manager.release = async (owner) => {
    manager.ai.deleteOwner(owner);
    await Promise.all(
      [...activeDownloads.values()]
        .filter((x) => x.owner === owner)
        .map((x) => x.item.cancel().catch(() => {}))
    );
    await Promise.all(
      [...tabs.values()]
        .filter((tab) => tab.owner === owner)
        .map((tab) => manager.registry.close(tab))
    );
  };
  manager.close = async () => {
    if (closed) return;
    closed = true;
    manager.ai.dispose();
    await Promise.all([...activeDownloads.values()].map((x) => x.item.cancel().catch(() => {})));
    await context.close();
    for (const tab of [...tabs.values()]) finishTab(tab);
  };
  return manager;
}
