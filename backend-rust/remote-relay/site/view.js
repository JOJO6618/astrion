const mount = location.pathname.match(/^\/d\/[0-9a-f]{32}\//)?.[0];
const notice = document.getElementById('notice');
const status = document.getElementById('status');
const allowedHeaders = new Set([
  'accept',
  'accept-language',
  'content-type',
  'range',
  'if-none-match',
  'x-csrf-token',
  'x-astrion-workspace-id',
  'x-requested-with'
]);
let context;
let active;
let displayed;

function live(page) {
  return page && (page === active || page === displayed);
}

function hostUrl(path) {
  if (
    typeof path !== 'string' ||
    !path.startsWith('/') ||
    path.startsWith('//') ||
    /[\\\x00-\x1f]/.test(path)
  )
    throw new Error('无效的设备路径');
  const url = new URL(path, location.origin);
  if (url.origin !== location.origin || url.pathname.startsWith('//'))
    throw new Error('无效的设备路径');
  return url;
}
function pagePath(path) {
  const url = hostUrl(path);
  if (/^\/(?:d|\.astrion)(?:\/|$)/.test(url.pathname)) throw new Error('无效的设备页面');
  return url.pathname + url.search + url.hash;
}
function visiblePath() {
  return '/' + location.pathname.slice(mount.length) + location.search + location.hash;
}
function closePage(page = active) {
  if (!page) return;
  clearTimeout(page.loadTimer);
  page.lifetime.abort();
  page.port?.close();
  page.frame?.remove();
  if (active === page) active = null;
  if (displayed === page) displayed = null;
}
function showError(message) {
  if (active !== displayed) closePage(active);
  active = displayed;
  if (displayed) {
    displayed.frame.inert = false;
    writeAddress(displayed.path, false, displayed);
  }
  status.textContent = message;
  notice.hidden = false;
}
function waitForFrame(page, timeout, message) {
  clearTimeout(page.loadTimer);
  page.loadTimer = setTimeout(() => {
    if (page === active) showError(message);
  }, timeout);
}
function storeFor(area) {
  if (area === 'local') return localStorage;
  if (area === 'session') return sessionStorage;
  throw new Error('无效的存储区域');
}
function storagePrefix() {
  return `astrion.device.${context.view}.`;
}
function entries(area) {
  const result = [];
  try {
    const store = storeFor(area),
      prefix = storagePrefix();
    for (let i = 0; i < store.length; i++) {
      const key = store.key(i);
      if (key?.startsWith(prefix)) result.push([key.slice(prefix.length), store.getItem(key)]);
    }
  } catch {
    /* Browser storage may be disabled. */
  }
  return result;
}
function save({ area, key, value }) {
  if (typeof key !== 'string' || key.length > 2048) return;
  try {
    const store = storeFor(area),
      name = storagePrefix() + key;
    if (value === null) store.removeItem(name);
    else if (typeof value === 'string') store.setItem(name, value);
  } catch {
    /* Keep this document's in-memory copy if storage is full. */
  }
}

async function hostRequest(path, method, inputHeaders, body, signal) {
  const target = hostUrl(path);
  const headers = new Headers({ 'X-Astrion-View': '1', 'X-Astrion-Window': context.view });
  for (const [name, value] of new Headers(inputHeaders))
    if (allowedHeaders.has(name)) headers.set(name, value);
  const query = new URLSearchParams({ path: target.pathname + target.search });
  const reply = await fetch(mount + '.astrion/http?' + query, {
    method,
    headers,
    body,
    signal,
    credentials: 'same-origin',
    redirect: 'error',
    cache: 'no-store'
  });
  if (reply.headers.get('x-astrion-exit') === '1') {
    location.replace('/');
    throw new Error('已退出设备');
  }
  if (!reply.headers.has('x-astrion-host-status')) {
    if (reply.status === 401 || reply.status === 403)
      showError('设备访问已失效，请回到设备列表重新打开。');
    throw new Error(`电脑暂时无法响应（HTTP ${reply.status}）`);
  }
  return reply;
}

// Existing paired Hosts predate the application-page response marker. Only their
// built-in routes may install an application document. Files and previews never qualify.
function legacyPage(path) {
  return /^\/(?:|login|new|chat(?:\/new)?|settings(?:\/[\w-]+)?|git|schedules|workflows|workflow\/[\w%-]+|terminal|admin\/policy|(?:chat\/)?(?:conv_)?(?:\d{8}_\d{6}_\d{3}|import_[a-f0-9]{32}))$/.test(
    path
  );
}
function writeAddress(path, push, page = active) {
  const address = mount + pagePath(path).slice(1);
  const changed = address !== location.pathname + location.search + location.hash;
  history[push && changed ? 'pushState' : 'replaceState'](
    { remote_document: page?.documentId, host_state: page?.state ?? null },
    '',
    address
  );
}
async function navigate(path, push = false, state = null) {
  if (active !== displayed) closePage(active);
  if (displayed) displayed.frame.inert = true;
  else {
    notice.hidden = false;
    status.textContent = '正在连接电脑…';
  }
  const page = {
    lifetime: new AbortController(),
    requests: new Map(),
    documentId: crypto.randomUUID(),
    push,
    state
  };
  active = page;
  try {
    let current = pagePath(path);
    let reply, hostStatus;
    for (let redirects = 0; ; redirects++) {
      reply = await hostRequest(current, 'GET', [], undefined, page.lifetime.signal);
      if (page !== active) return;
      hostStatus = Number(reply.headers.get('x-astrion-host-status'));
      if (![301, 302, 303, 307, 308].includes(hostStatus)) break;
      if (redirects >= 12) throw new Error('电脑页面重定向次数过多。');
      current = pagePath(reply.headers.get('x-astrion-host-location'));
    }
    if (
      !reply.ok ||
      !(hostStatus >= 200 && hostStatus < 300) ||
      !reply.headers.get('content-type')?.startsWith('text/html') ||
      (reply.headers.get('x-astrion-application-page') !== '1' &&
        !legacyPage(hostUrl(current).pathname))
    ) {
      throw new Error(
        `无法显示这台电脑的页面（HTTP ${reply.headers.get('x-astrion-host-status')}）`
      );
    }
    page.html = await reply.text();
    if (page !== active) return;
    page.path = current;
    const frame = document.createElement('iframe');
    frame.id = 'device-frame';
    frame.title = '设备上的 Astrion';
    frame.setAttribute('sandbox', 'allow-scripts allow-forms allow-downloads');
    frame.referrerPolicy = 'no-referrer';
    frame.hidden = true;
    const bootstrap = hostUrl(current);
    page.nonce = crypto.randomUUID();
    bootstrap.hash = 'astrion-frame=' + page.nonce;
    frame.src = bootstrap.href;
    page.frame = frame;
    waitForFrame(page, 30000, '设备界面未能加载，请刷新重试或返回设备列表。');
    document.body.append(frame);
  } catch (error) {
    if (page === active) showError(error.message);
  }
}

async function forward(page, message) {
  const { id, path, method, headers, body } = message;
  if (!Number.isSafeInteger(id) || page.requests.has(id)) return;
  const controller = new AbortController();
  page.requests.set(id, controller);
  const cancel = () => controller.abort();
  page.lifetime.signal.addEventListener('abort', cancel, { once: true });
  try {
    if (
      !['GET', 'HEAD', 'POST', 'PUT', 'PATCH', 'DELETE', 'OPTIONS'].includes(method) ||
      (body != null && (!(body instanceof ArrayBuffer) || body.byteLength > 16 * 1024 * 1024))
    )
      throw new Error('无效的网页请求');
    const reply = await hostRequest(path, method, headers, body, controller.signal);
    const data = await reply.arrayBuffer();
    if (!live(page)) return;
    const resultHeaders = [...reply.headers].filter(([name]) =>
      [
        'content-type',
        'content-disposition',
        'content-range',
        'accept-ranges',
        'etag',
        'retry-after'
      ].includes(name)
    );
    const next = reply.headers.get('x-astrion-host-location');
    if (next) resultHeaders.push(['location', next]);
    page.port.postMessage(
      {
        type: 'reply',
        id,
        status: Number(reply.headers.get('x-astrion-host-status')),
        headers: resultHeaders,
        data
      },
      [data]
    );
  } catch (error) {
    if (live(page)) page.port.postMessage({ type: 'error', id, message: error.message });
  } finally {
    page.lifetime.signal.removeEventListener('abort', cancel);
    page.requests.delete(id);
  }
}

window.addEventListener('message', (event) => {
  const page = active,
    message = event.data;
  if (
    !page?.frame ||
    event.source !== page.frame.contentWindow ||
    event.origin !== 'null' ||
    !message
  )
    return;
  if (message.type === 'astrion.navigate') {
    // An unannounced full navigation only requests a new, independently bootstrapped frame.
    try {
      void navigate(pagePath(message.path), true);
    } catch {
      /* Outside the Host. */
    }
    return;
  }
  if (
    message.type !== 'astrion.ready' ||
    !page.nonce ||
    message.nonce !== page.nonce ||
    event.ports.length !== 1
  )
    return;
  page.nonce = null;
  const port = event.ports[0];
  page.port = port;
  if (!displayed) status.textContent = '正在载入电脑界面…';
  waitForFrame(page, 90000, '等待电脑界面启动超时，请刷新重试或返回设备列表。');
  port.onmessage = ({ data }) => {
    if (!live(page) || !data) return;
    if (data.type === 'fetch') void forward(page, data);
    if (data.type === 'cancel') page.requests.get(data.id)?.abort();
    if (data.type === 'download' && typeof window.astrionSaveDocument === 'function') {
      window.astrionSaveDocument(data.name, data.bytes);
    }
    if (data.type === 'storage') save(data);
    if (
      data.type === 'traverse' &&
      page === displayed &&
      page === active &&
      Number.isSafeInteger(data.delta) &&
      data.delta !== 0
    )
      history.go(data.delta);
    if ((data.type === 'path' || data.type === 'navigate') && page === active) {
      try {
        const path = pagePath(data.path);
        if (data.type === 'navigate') void navigate(path, data.push === true);
        else {
          page.path = path;
          page.state = data.state ?? null;
          if (page === displayed) writeAddress(path, data.push === true, page);
        }
      } catch {
        /* Invalid device path. */
      }
    }
    if (data.type === 'mounted' && page === active) {
      clearTimeout(page.loadTimer);
      if (displayed && displayed !== page) closePage(displayed);
      displayed = page;
      writeAddress(page.path, page.push, page);
      notice.hidden = true;
      page.frame.inert = false;
      page.frame.hidden = false;
    }
    if (data.type === 'failed' && page === active)
      showError('设备界面加载失败。' + String(data.message).slice(0, 200));
  };
  port.postMessage({
    type: 'init',
    html: page.html,
    path: page.path,
    state: page.state,
    assets: context.assets,
    saveFiles: typeof window.astrionSaveDocument === 'function',
    local: entries('local'),
    session: entries('session')
  });
  page.html = null;
});
window.addEventListener('popstate', (event) => {
  if (!context) return;
  const path = visiblePath();
  if (displayed && event.state?.remote_document === displayed.documentId) {
    if (active !== displayed) closePage(active);
    active = displayed;
    displayed.frame.inert = false;
    displayed.path = path;
    displayed.state = event.state.host_state ?? null;
    notice.hidden = true;
    displayed.port.postMessage({ type: 'history', path, state: displayed.state });
  } else void navigate(path, false, event.state?.host_state ?? null);
});
window.addEventListener('astrion.remote.refresh', () => {
  if (context) void navigate(displayed?.path || visiblePath());
});

try {
  if (!mount) throw new Error('设备地址无效。');
  const reply = await fetch(mount + '.astrion/context', {
    headers: { 'X-Astrion-View': '1' },
    credentials: 'same-origin',
    cache: 'no-store'
  });
  if (!reply.ok) throw new Error('请回到设备列表，登录后重新打开这台电脑。');
  context = await reply.json();
  try {
    const key = 'astrion.remote.resume.' + context.view;
    const resumed = sessionStorage.getItem(key);
    save({ area: 'session', key: 'astrion.remote.view', value: context.view });
    if (resumed !== null) {
      save({ area: 'session', key: 'astrion.remote.resume', value: resumed });
      sessionStorage.removeItem(key);
    }
  } catch {
    /* Storage is optional. */
  }
  await navigate(visiblePath());
} catch (error) {
  showError(error.message);
}
