import { readonly, shallowRef } from 'vue';

export const DEFAULT_CONVERSATION_FONT_SIZE = 15;
export const MIN_CONVERSATION_FONT_SIZE = 13;
export const MAX_CONVERSATION_FONT_SIZE = 24;

const PENDING_PREFIX = 'pending:';
export type ConversationFontFamily = 'serif' | 'sans-serif';

type DesktopFontBridge = {
  conversationFontSize?: (size: number) => void;
  onConversationFontSizeChange?: (callback: (size: number) => void) => void;
  conversationFontFamily?: (family: ConversationFontFamily) => void;
  onConversationFontFamilyChange?: (callback: (family: ConversationFontFamily) => void) => void;
};

function desktopBridge() {
  return (window as { astrionWindow?: DesktopFontBridge }).astrionWindow;
}

export function normalizeConversationFontSize(value: unknown): number {
  const parsed = typeof value === 'string' && value.trim() ? Number(value) : value;
  if (typeof parsed !== 'number' || !Number.isInteger(parsed))
    return DEFAULT_CONVERSATION_FONT_SIZE;
  return Math.min(MAX_CONVERSATION_FONT_SIZE, Math.max(MIN_CONVERSATION_FONT_SIZE, parsed));
}

function parseFontFamily(value: unknown): ConversationFontFamily | undefined {
  return value === 'serif' || value === 'sans-serif' ? value : undefined;
}

function createFontPreference<T extends string | number>(
  key: string,
  initial: T,
  parse: (value: unknown) => T | undefined,
  render: (value: T) => void,
  broadcast: (value: T) => void
) {
  const current = shallowRef<T>(initial);
  let pendingShellValue: T | undefined;

  function readCache() {
    try {
      return localStorage.getItem(key);
    } catch {
      return null;
    }
  }

  function cache(value: string) {
    try {
      localStorage.setItem(key, value);
    } catch {
      /* The account save can still proceed. */
    }
  }

  function apply(value: T) {
    if (current.value === value) return;
    current.value = value;
    render(value);
  }

  function syncFromCache() {
    apply(parse(readCache()?.replace(PENDING_PREFIX, '')) ?? initial);
  }

  function hasPending() {
    return readCache()?.startsWith(PENDING_PREFIX) === true;
  }

  function confirmSaved(value: T) {
    if (readCache() === `${PENDING_PREFIX}${value}`) cache(String(value));
  }

  function hydrate(value: unknown, cacheAtRequestStart: string | null) {
    const next = parse(value);
    if (next === undefined || (pendingShellValue !== undefined && pendingShellValue !== next))
      return;
    pendingShellValue = undefined;
    const cached = readCache();
    if (cached !== cacheAtRequestStart) return;
    if (cached?.startsWith(PENDING_PREFIX)) {
      syncFromCache();
      confirmSaved(next);
    } else {
      apply(next);
      cache(String(next));
    }
  }

  function select(value: T) {
    apply(value);
    cache(`${PENDING_PREFIX}${value}`);
    broadcast(value);
  }

  function receive(value: T) {
    // The quick window lives on a separate origin. Ignore server snapshots until they catch up.
    pendingShellValue = value;
    apply(value);
  }

  function syncFromDesktop(value: T) {
    if (readCache() === null) apply(value);
    else syncFromCache();
  }

  return {
    value: readonly(current),
    readCache,
    syncFromCache,
    hasPending,
    confirmSaved,
    hydrate,
    select,
    receive,
    syncFromDesktop,
    key
  };
}

const fontSize = createFontPreference(
  'astrion.conversationFontSize',
  DEFAULT_CONVERSATION_FONT_SIZE,
  (value) =>
    typeof value === 'number' || typeof value === 'string'
      ? normalizeConversationFontSize(value)
      : undefined,
  (value) =>
    document.documentElement.style.setProperty(
      '--conversation-font-preference',
      String(value / DEFAULT_CONVERSATION_FONT_SIZE)
    ),
  (value) => desktopBridge()?.conversationFontSize?.(value)
);
const fontFamily = createFontPreference<ConversationFontFamily>(
  'astrion.conversationFontFamily',
  'sans-serif',
  parseFontFamily,
  (value) => {
    document.documentElement.dataset.conversationFont = value;
  },
  (value) => desktopBridge()?.conversationFontFamily?.(value)
);

export const conversationFontSize = fontSize.value;
export const readConversationFontSizeCache = fontSize.readCache;
export const hasPendingConversationFontSize = fontSize.hasPending;
export const confirmConversationFontSizeSaved = fontSize.confirmSaved;
export const selectConversationFontSize = fontSize.select;
export const receiveConversationFontSize = fontSize.receive;
export function hydrateConversationFontSize(value: unknown, cached: string | null) {
  if (typeof value === 'number') fontSize.hydrate(value, cached);
}

export const conversationFontFamily = fontFamily.value;
export const readConversationFontFamilyCache = fontFamily.readCache;
export const hasPendingConversationFontFamily = fontFamily.hasPending;
export const confirmConversationFontFamilySaved = fontFamily.confirmSaved;
export const hydrateConversationFontFamily = fontFamily.hydrate;
export const selectConversationFontFamily = fontFamily.select;
export const receiveConversationFontFamily = fontFamily.receive;

// Chrome, notifications and other same-origin windows only need the shared typeface.
export function installFontPreferences({ includeConversationSize = false } = {}) {
  const preferences = includeConversationSize ? [fontSize, fontFamily] : [fontFamily];
  preferences.forEach((preference) => preference.syncFromCache());
  if (includeConversationSize)
    desktopBridge()?.onConversationFontSizeChange?.(fontSize.syncFromDesktop);
  desktopBridge()?.onConversationFontFamilyChange?.(fontFamily.syncFromDesktop);
  window.addEventListener('storage', (event) => {
    for (const preference of preferences) {
      if (event.key === preference.key || event.key === null) preference.syncFromCache();
    }
  });
  // A hidden Electron view may resume after the storage notification was queued.
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState !== 'visible') return;
    for (const preference of preferences) {
      if (preference.readCache() !== null) preference.syncFromCache();
    }
  });
}
