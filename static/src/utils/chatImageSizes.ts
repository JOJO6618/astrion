// A small, synchronous display cache. The first layout after virtual remount
// needs the dimensions before the browser can measure the message.
export type ImageSize = readonly [number, number];
const STORAGE_KEY = 'astrion.chat.image-sizes.v1';
const LIMIT = 2048;

// Keep paths, media IDs and signed URL query strings out of localStorage.
// A collision could only affect a temporary size hint, never the request URL.
export function imageSizeKey(scope: string, src: string): string {
  const input = JSON.stringify([scope, src]);
  let a = 2166136261;
  let b = 5381;
  for (let i = 0; i < input.length; i++) {
    const code = input.charCodeAt(i);
    a = Math.imul(a ^ code, 16777619);
    b = Math.imul(b, 33) ^ code;
  }
  return `${(a >>> 0).toString(36)}-${(b >>> 0).toString(36)}`;
}

function validSide(n: unknown): n is number {
  return typeof n === 'number' && Number.isInteger(n) && n > 0 && n <= 1000000;
}

function readSizes() {
  const sizes = new Map<string, ImageSize>();
  try {
    const rows = JSON.parse(localStorage.getItem(STORAGE_KEY) || '[]');
    if (Array.isArray(rows)) {
      for (const row of rows.slice(-LIMIT)) {
        if (
          Array.isArray(row) &&
          typeof row[0] === 'string' &&
          validSide(row[1]) &&
          validSide(row[2])
        ) {
          sizes.set(row[0], [row[1], row[2]]);
        }
      }
    }
  } catch {
    // Disabled storage or a corrupt cache must not prevent image display.
  }
  return sizes;
}

let sizes: Map<string, ImageSize> | undefined;
const pending = new Map<string, ImageSize>();

export function cachedImageSize(key: string) {
  sizes ??= readSizes();
  return pending.get(key) ?? sizes.get(key);
}

export function rememberImageSize(key: string, width: number, height: number) {
  if (!validSide(width) || !validSide(height)) return;
  const known = cachedImageSize(key);
  if (known?.[0] === width && known[1] === height) return;
  if (!pending.size) queueMicrotask(flushSizes);
  pending.set(key, [width, height]);
}

function flushSizes() {
  // Merge other tabs' recent writes. Store only the most recent size changes.
  const merged = readSizes();
  for (const [key, size] of pending) {
    merged.delete(key);
    merged.set(key, size);
  }
  const entries = [...merged].slice(-LIMIT);
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(entries.map(([key, [w, h]]) => [key, w, h])));
    sizes = new Map(entries);
  } catch {
    sizes = new Map([...(sizes ?? []), ...pending].slice(-LIMIT));
  }
  pending.clear();
}
