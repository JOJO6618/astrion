import { readonly, shallowRef } from 'vue';

export const DEFAULT_CONVERSATION_FONT_SIZE = 15;
export const MIN_CONVERSATION_FONT_SIZE = 13;
export const MAX_CONVERSATION_FONT_SIZE = 24;

const STORAGE_KEY = 'astrion.conversationFontSize';
const PENDING_PREFIX = 'pending:';
const size = shallowRef(DEFAULT_CONVERSATION_FONT_SIZE);
export const conversationFontSize = readonly(size);
let pendingShellSize: number | null = null;

type DesktopFontSizeBridge = {
  conversationFontSize?: (size: number) => void;
  onConversationFontSizeChange?: (callback: (size: number) => void) => void;
};

function desktopBridge() {
  return (window as { astrionWindow?: DesktopFontSizeBridge }).astrionWindow;
}

export function normalizeConversationFontSize(value: unknown): number {
  const parsed = typeof value === 'string' && value.trim() ? Number(value) : value;
  if (typeof parsed !== 'number' || !Number.isInteger(parsed)) return DEFAULT_CONVERSATION_FONT_SIZE;
  return Math.min(MAX_CONVERSATION_FONT_SIZE, Math.max(MIN_CONVERSATION_FONT_SIZE, parsed));
}

export function readConversationFontSizeCache(): string | null {
  try {
    return localStorage.getItem(STORAGE_KEY);
  } catch {
    return null;
  }
}

function cache(value: string) {
  try {
    localStorage.setItem(STORAGE_KEY, value);
  } catch {
    // The current view can still apply its choice and save it to the account.
  }
}

function apply(value: number) {
  if (size.value === value) return;
  size.value = value;
  document.documentElement.style.setProperty(
    '--conversation-font-preference',
    String(value / DEFAULT_CONVERSATION_FONT_SIZE)
  );
}

function syncFromCache() {
  const current = readConversationFontSizeCache();
  apply(normalizeConversationFontSize(current?.replace(PENDING_PREFIX, '')));
}

export function installConversationFontSize() {
  syncFromCache();
  desktopBridge()?.onConversationFontSizeChange?.((value) => {
    if (readConversationFontSizeCache() === null) apply(normalizeConversationFontSize(value));
    else syncFromCache();
  });
  window.addEventListener('storage', (event) => {
    if (event.key === STORAGE_KEY || event.key === null) syncFromCache();
  });
  // A hidden Electron view may resume after the storage notification was queued.
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible' && readConversationFontSizeCache() !== null) {
      syncFromCache();
    }
  });
}

export function hydrateConversationFontSize(value: unknown, cacheAtRequestStart: string | null) {
  if (typeof value !== 'number') return;
  const next = normalizeConversationFontSize(value);
  if (pendingShellSize !== null && pendingShellSize !== next) return;
  pendingShellSize = null;
  const current = readConversationFontSizeCache();
  if (current !== cacheAtRequestStart) return;
  if (current?.startsWith(PENDING_PREFIX)) {
    syncFromCache();
    confirmConversationFontSizeSaved(next);
    return;
  }
  apply(next);
  cache(String(next));
}

export function selectConversationFontSize(value: number) {
  const next = normalizeConversationFontSize(value);
  apply(next);
  cache(`${PENDING_PREFIX}${next}`);
  desktopBridge()?.conversationFontSize?.(next);
}

export function hasPendingConversationFontSize() {
  return readConversationFontSizeCache()?.startsWith(PENDING_PREFIX) === true;
}

export function confirmConversationFontSizeSaved(value: number) {
  if (readConversationFontSizeCache() === `${PENDING_PREFIX}${value}`) cache(String(value));
}

// The desktop quick window has its own origin and receives the change from Electron.
export function receiveConversationFontSize(value: number) {
  pendingShellSize = normalizeConversationFontSize(value);
  apply(pendingShellSize);
}
