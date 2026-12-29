import { fileRequestUrl, withWorkspaceScope } from '@/app/methods/workspaceRequestScope';
import { fileReference } from '@/utils/fileOrigin';

export type Kind = 'image' | 'audio' | 'video';
export interface MediaItem {
  kind: Kind;
  src: string;
  name: string;
  poster: string;
}
export type MediaGroup = MediaItem[] | 'mediaMixed' | 'mediaInvalid';

function infer(src: string): Kind | undefined {
  const path = src.split(/[?#]/)[0];
  if (/\.(mp4|m4v|mov|webm|mkv|ogv)$/i.test(path)) return 'video';
  if (/\.(mp3|m4a|wav|flac|ogg|oga|aac|opus|weba)$/i.test(path)) return 'audio';
  if (/\.(png|jpe?g|webp|svg|gif|avif|bmp|apng|heic|heif)$/i.test(path)) return 'image';
}

// Read only quoted data attributes. Never pass response markup to an HTML element.
function attrs(text: string) {
  const fields: Record<string, string> = Object.create(null);
  const attr = /\s+([a-z]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/iy;
  while (attr.lastIndex < text.trimEnd().length) {
    const match = attr.exec(text);
    if (!match || match[1].toLowerCase() in fields) return null;
    fields[match[1].toLowerCase()] = (match[2] ?? match[3])
      .replace(/&quot;/g, '"')
      .replace(/&apos;/g, "'")
      .replace(/&lt;/g, '<')
      .replace(/&gt;/g, '>')
      .replace(/&amp;/g, '&');
  }
  return fields;
}

export function parseMedia(text: string): MediaGroup {
  const root = /^<show[_-]media\b((?:[^>"']|"[^"]*"|'[^']*')*?)\s*(\/)?>/i.exec(text);
  if (!root) return 'mediaInvalid';
  const header = attrs(root[1]);
  if (!header) return 'mediaInvalid';
  let body = text.slice(root[0].length);
  if (!root[2]) {
    const close = /<\/show[_-]media\s*>$/i.exec(body);
    if (!close) return 'mediaInvalid';
    body = body.slice(0, close.index).trim();
  }
  const items: MediaItem[] = [];
  const append = (data: Record<string, string> | null, tag?: string) => {
    if (!data?.src?.trim()) return false;
    const src = data.src.trim();
    const known = infer(src);
    const kind = (tag || data.type || known || 'image').toLowerCase();
    if (kind !== 'image' && kind !== 'video' && kind !== 'audio') return false;
    if ((known && kind !== known) || (data.type && data.type.toLowerCase() !== kind)) return false;
    items.push({
      kind,
      src,
      name: data.title || data.alt || '',
      poster: data.poster?.trim() || ''
    });
    return true;
  };
  if (!body) return append(header) ? items : 'mediaInvalid';
  if (header.src || root[2]) return 'mediaInvalid';
  const child = /\s*<(image|video|audio)\b((?:[^>"']|"[^"]*"|'[^']*')*?)\/\s*>/iy;
  while (child.lastIndex < body.length) {
    const match = child.exec(body);
    if (!match || !append(attrs(match[2]), match[1])) return 'mediaInvalid';
    if (items[items.length - 1].kind !== items[0].kind) return 'mediaMixed';
  }
  return items;
}

export function mediaUrl(src: string, chat: boolean, origin?: string) {
  if (!src || /\p{Cc}/u.test(src) || src.startsWith('//')) return '';
  if (/^https?:\/\//i.test(src)) {
    try {
      const url = new URL(src);
      return url.username || url.password ? '' : url.href;
    } catch {
      return '';
    }
  }
  if (chat)
    return /^sha256:[a-f0-9]{64}$/.test(src)
      ? withWorkspaceScope(`/api/chat/media/${encodeURIComponent(src)}`)
      : '';
  if (/^[a-z][\w+.-]*:/i.test(src) && !/^[a-z]:[\\/]/i.test(src)) return '';
  if (src.startsWith('/user_upload/')) return withWorkspaceScope(src);
  return fileRequestUrl('/api/file/content', fileReference(src, origin));
}
