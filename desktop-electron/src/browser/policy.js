import { createHash } from 'node:crypto';
import { isIP } from 'node:net';
import { fileURLToPath } from 'node:url';

export const SECURE_WEB_PREFERENCES = Object.freeze({
  sandbox: true, contextIsolation: true, nodeIntegration: false,
  nodeIntegrationInSubFrames: false, webviewTag: false, webSecurity: true,
  allowRunningInsecureContent: false, spellcheck: true
});
export function profileKey(username) {
  if (typeof username !== 'string' || !username.trim()) throw new Error('browser_identity_required');
  return createHash('sha256').update(username.trim().toLowerCase()).digest('hex').slice(0, 32);
}
export function scopeKey(scope) {
  if (!scope || !['agent', 'chat'].includes(scope.mode)) throw new Error('invalid_browser_scope');
  const values = [scope.mode, scope.workspace || '', scope.conversation || 'new'];
  if (values.some(value => typeof value !== 'string' || value.length > 256 || /[\x00-\x1f]/.test(value))) throw new Error('invalid_browser_scope');
  return JSON.stringify(values);
}
/** 已绑定对话时，旧的稳定标签 key 作为别名，用于把 /new 阶段的标签迁移过来。 */
export function scopeAlias(scope) {
  if (typeof scope?.key !== 'string' || !scope.key || scope.key === scope.conversation) return '';
  if (scope.key.length > 256 || /[\x00-\x1f]/.test(scope.key)) throw new Error('invalid_browser_scope');
  return JSON.stringify([scope.mode, scope.workspace || '', scope.key]);
}
/** 浏览器 owner（`${profileKey}:${scopeId}`）中的对话作用域；格式不符返回空串。 */
export function ownerScopeId(owner) {
  if (typeof owner !== 'string') return '';
  const index = owner.indexOf(':');
  return index > 0 ? owner.slice(index + 1) : '';
}
/** 对话标签（导航快照行）对应的浏览器 owner 作用域；与 renderer 的 scope 推导一致，页面标签返回空串。 */
export function popoutScopeId(tab) {
  if (tab?.kind === 'page' && tab.page_type === 'asta' && tab.browser_scope?.conversation) { try { return scopeKey(tab.browser_scope); } catch { return ''; } }
  if (!tab || (tab.kind !== 'conv' && tab.kind !== 'new')) return '';
  try {
    return scopeKey({ mode: tab.conversation_kind, workspace: tab.workspace_id || '', conversation: tab.conversation_id || tab.key });
  } catch {
    return '';
  }
}
// Keep in sync with desktop/src-tauri/src/browser/policy.rs SEARCH_ENGINES.
export const SEARCH_ENGINES = {
  google: 'https://www.google.com/search?q=',
  bing_cn: 'https://cn.bing.com/search?q=',
  bing: 'https://www.bing.com/search?q=',
  baidu: 'https://www.baidu.com/s?wd='
};
export function searchURL(engine, query) {
  return `${SEARCH_ENGINES[engine] || SEARCH_ENGINES.google}${encodeURIComponent(query)}`;
}

const PROTOCOL = /^[a-z][a-z\d+.-]*:/i;
const SPECIAL = /^(?:https?|file|javascript|data|blob|about|chrome(?:-extension)?|devtools|view-source|mailto|tel|magnet|ftp|wss?|ssh|sftp|sms|sip|intent):/i;
const SEARCH_FILTER = /^(?:site|filetype|intitle|inurl|intext|before|after|related|ext):/i;

function implicitWebAddress(input, search) {
  if (input.startsWith('//')) {
    if (/^\/\/[\/\\]/.test(input)) throw new Error('invalid_browser_url');
    return `https:${input}`;
  }
  const authority = input.split(/[/?#]/, 1)[0];
  const withPort = /^[\p{L}\p{N}_.-]+:\d+$/u.test(authority);
  // Do not let opaque URIs (including numeric tel: destinations) become queries.
  if (PROTOCOL.test(input)) {
    if (search && SEARCH_FILTER.test(input)) return searchURL(search, input);
    if (!withPort || SPECIAL.test(input)) throw new Error('unsupported_browser_url');
  }
  const candidate = URL.parse(`https://${input}`);
  // A bad port on an intranet URL must not leak the path to a search provider.
  const numericAddress = /^\d+\.\d+\.\d+\.\d+(?::|$)/.test(authority) || /^\[[\da-f:.]+:/i.test(authority);
  if (numericAddress && !candidate) throw new Error('invalid_browser_url');
  const host = candidate?.hostname || '';
  const ip = isIP(host.replace(/^\[|\]$/g, ''));
  const domain = /\.(?:[a-z]{2,}|xn--[a-z0-9-]+)\.?$/i.test(host);
  if (search && !withPort && !domain && !numericAddress && host !== 'localhost') {
    return searchURL(search, input);
  }
  const local = host === 'localhost' || host.endsWith('.local') ||
    (withPort && !host.includes('.') && !ip) ||
    (ip === 4 && /^(?:127\.|10\.|192\.168\.|172\.(?:1[6-9]|2\d|3[01])\.|169\.254\.)/.test(host)) ||
    (ip === 6 && /^\[(?:::1\]|f[cd]|fe[89ab])/i.test(host));
  return `${local ? 'http' : 'https'}://${input}`;
}

/** search: false, or a search engine key (true means the default engine). Keywords become a search URL. */
export function navigationURL(value, search = false) {
  if (typeof value !== 'string' || value.length > 8192) throw new Error('invalid_browser_url');
  const input = value.trim();
  if (!input || input === 'about:blank') return 'about:blank';
  if (/[\x00-\x1f\x7f]/.test(input)) throw new Error('invalid_browser_url');
  const url = URL.parse(/^https?:\/\//i.test(input) ? input : implicitWebAddress(input, search));
  if (!url) throw new Error('invalid_browser_url');
  if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) throw new Error('unsupported_browser_url');
  return url.href;
}

export function conversationLinkURL(value, origin) {
  if (typeof value !== 'string' || value.length > 8192 || !/^https?:\/\//i.test(value)) return null;
  const url = URL.parse(value);
  if (!url || url.origin === origin || url.username || url.password) return null;
  return url.href;
}

// Only the confirmed, trusted address-bar command can dispatch to the OS.
export function externalProtocolURL(value) {
  if (typeof value !== 'string' || value.length > 8192 || /[\x00-\x1f\x7f\\]|%0[ad]|%00/i.test(value)) throw new Error('invalid_browser_url');
  const url = URL.parse(value);
  if (!url || url.username || url.password) throw new Error('invalid_browser_url');
  if (url.protocol === 'ftp:' && /^ftp:\/\//i.test(value) && url.hostname) return url.href;
  if (!url.host && !/^[a-z]+:\/\//i.test(value)) {
    if (url.protocol === 'mailto:' && (url.pathname || url.search) &&
        ![...url.searchParams.keys()].some(key => /^attach(?:ment)?$/i.test(key))) return url.href;
    if (url.protocol === 'tel:' && /^\+?[\d(). -]+$/.test(url.pathname)) return url.href;
    if (url.protocol === 'magnet:' && url.searchParams.get('xt')?.startsWith('urn:')) return url.href;
  }
  throw new Error('unsupported_browser_url');
}

export function manualNavigationURL(value, search = false) {
  if (typeof value !== 'string' || !/^file:/i.test(value.trim())) return navigationURL(value, search);
  if (value.length > 8192 || /[\x00-\x1f\x7f]/.test(value)) throw new Error('invalid_browser_url');
  const url = new URL(value.trim());
  if (url.protocol !== 'file:' || (url.hostname && url.hostname !== 'localhost') || url.username || url.password) throw new Error('unsupported_browser_url');
  const path = fileURLToPath(url);
  if (/^[\\/]{2}/.test(path) || /[\x00-\x1f\x7f]/.test(path)) throw new Error('unsupported_browser_url');
  return url.href;
}
export function isLocalFile(value) {
  try { return /^file:/i.test(value || '') && !!manualNavigationURL(value); } catch { return false; }
}
export function clipBounds(rect, mainBounds) {
  if (!rect || !['x', 'y', 'width', 'height'].every(key => Number.isFinite(rect[key]))) return null;
  const x = Math.max(0, Math.round(rect.x)), y = Math.max(0, Math.round(rect.y));
  const width = Math.min(Math.max(0, Math.floor(rect.width)), mainBounds.width - x);
  const height = Math.min(Math.max(0, Math.floor(rect.height)), mainBounds.height - y);
  if (width < 1 || height < 1) return null;
  return { x: mainBounds.x + x, y: mainBounds.y + y, width, height };
}
// 与 Rust 对话页面路径一致（web_assets.rs）。
// 对话页是裸路径 /<id>，旧式 /conv_<id> 仍兼容。
export function browserRoute(pathname) {
  return /^\/(?:$|asta\/?$|new\/?$|(?:conv_)?(?:\d{8}_\d{6}_\d{3}|(?:import|asta_dispatch)_[0-9a-f]{32})\/?$|chat(?:\/[^/]+)?\/?$)/.test(pathname);
}
export function trustedFrame(event, view, origin, route = browserRoute) {
  try {
    const frame = event.senderFrame;
    const url = new URL(frame.url);
    return event.sender === view.webContents && frame === view.webContents.mainFrame && url.origin === origin
      && route(url.pathname);
  } catch { return false; }
}
export function safeFilename(value) {
  const name = String(value || 'download').replace(/[\x00-\x1f<>:"/\\|?*]/g, '_').replace(/^\.+/, '').slice(0, 160);
  return name || 'download';
}
