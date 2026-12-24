// Website capabilities belong to the Chromium profile, independently of AI action grants.
export const DEFAULTS = Object.freeze({
  sound: 'block', geolocation: 'ask', camera: 'ask', microphone: 'ask',
  notifications: 'ask', clipboard: 'ask', fullscreen: 'allow', pointerLock: 'ask',
  popups: 'block', multipleDownloads: 'ask'
});

export function siteOrigin(value) {
  try {
    const url = new URL(value);
    if (url.protocol === 'http:' || url.protocol === 'https:') return url.origin;
    // A file has an opaque origin. Never group unrelated local projects under "null".
    if (url.protocol === 'file:' && !url.host) {
      url.search = ''; url.hash = '';
      return url.href;
    }
  } catch { /* No site identity for empty or internal tabs. */ }
  return '';
}

function valid(key, value) {
  return Object.hasOwn(DEFAULTS, key) && (value === 'allow' || value === 'block' ||
    (value === 'ask' && key !== 'sound' && key !== 'popups'));
}

function clean(values) {
  return Object.fromEntries(Object.entries(values || {}).filter(([key, value]) => valid(key, value)));
}

export function readPolicy(saved) {
  const sites = {};
  for (const [origin, values] of Object.entries(saved?.sites || {})) {
    const rules = clean(values);
    if (origin && siteOrigin(origin) === origin && Object.keys(rules).length) sites[origin] = rules;
  }
  return { defaults: { ...DEFAULTS, ...clean(saved?.defaults) }, sites };
}

export function changePolicy(current, { origin, key, value }) {
  if (typeof key !== 'string') throw new Error('invalid_browser_permission');
  if (origin !== null && (!origin || siteOrigin(origin) !== origin)) throw new Error('invalid_browser_site');
  const global = origin === null;
  const row = { ...(global ? current.defaults : current.sites[origin]) };
  if (key === '*' && value === 'reset') {
    if (global) return { ...current, defaults: { ...DEFAULTS } };
    for (const name of Object.keys(row)) delete row[name];
  } else if (value === 'inherit' && !global && Object.hasOwn(DEFAULTS, key)) delete row[key];
  else if (valid(key, value)) row[key] = value;
  else throw new Error('invalid_browser_permission');
  if (global) return { ...current, defaults: row };
  const sites = { ...current.sites };
  if (Object.keys(row).length) sites[origin] = row;
  else delete sites[origin];
  return { ...current, sites };
}

export function permissionKeys(permission, details = {}) {
  if (permission === 'media') {
    const types = details.mediaTypes ?? [details.mediaType];
    if (!Array.isArray(types) || types.some(type => type !== 'video' && type !== 'audio')) return [];
    return [...new Set(types.map(type => type === 'video' ? 'camera' : 'microphone'))];
  }
  if (permission === 'clipboard-read' || permission === 'deprecated-sync-clipboard-read') return ['clipboard'];
  return ['notifications', 'geolocation', 'pointerLock', 'fullscreen'].includes(permission) ? [permission] : [];
}
