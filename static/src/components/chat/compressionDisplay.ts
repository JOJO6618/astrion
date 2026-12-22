import type { ChatMessage } from '@/chat/types';

export interface CompressionPreview {
  summary_id: string;
  text: string;
  stage?: string;
  enter?: boolean;
  retry?: number;
  max_retries?: number;
  retry_waiting?: boolean;
  done?: boolean;
  conversation_id?: string;
}

export interface CompressionArchive {
  id: string;
  valid: boolean;
  after_message_id?: string;
  message_ids: string[];
  content: string;
}

export function isCompressionMessage(message: any): boolean {
  const meta = message?.metadata;
  const source = String(
    meta?.message_source || meta?.source || message?.message_source || message?.source
  )
    .trim()
    .toLowerCase();
  return message?.role === 'user' && (source === 'compression' || source === 'compression_handoff');
}

export function summaryText(message: any): string {
  if (typeof message.metadata?.summary_text === 'string') return message.metadata.summary_text;
  return typeof message.content === 'string' ? message.content : '';
}

function displayRow(id: string, text: string, preview?: CompressionPreview) {
  return {
    id,
    role: 'user',
    content: text,
    preview,
    metadata: { message_source: 'compression_handoff', visibility: 'compact', starts_work: false }
  };
}

// Chat archives belong to a path, never to the editable message tree. The anchor
// is the last visible message at generation time, not the end of the old prefix.
export function chatArchiveRows(path: ChatMessage[], archives?: CompressionArchive[]) {
  const rows = new Map<string, ReturnType<typeof displayRow>[]>();
  if (!Array.isArray(archives) || !archives.length) return rows;
  const ids = path.map((m) => m.message_id);
  const visible = new Set(
    path
      .filter((m) => m.role !== 'tool' && m.metadata?.visibility !== 'hidden')
      .map((m) => m.message_id)
  );
  for (const entry of archives) {
    if (
      !entry?.valid ||
      !entry.id ||
      !entry.content ||
      !Array.isArray(entry.message_ids) ||
      !entry.message_ids.length ||
      !entry.message_ids.every((id, i) => ids[i] === id)
    )
      continue;
    const anchor =
      entry.after_message_id || [...entry.message_ids].reverse().find((id) => visible.has(id));
    if (!anchor || !visible.has(anchor)) continue;
    const group = rows.get(anchor) || [];
    group.push(displayRow(entry.id, entry.content));
    rows.set(anchor, group);
  }
  return rows;
}

export function withCompressionRows(
  messages: any[],
  preview?: CompressionPreview | null,
  archives?: ReturnType<typeof chatArchiveRows>
) {
  const result = archives?.size
    ? messages.flatMap((m) => [m, ...(archives.get(m.messageId) || [])])
    : messages;
  if (!preview?.summary_id || result.some((m) => m.id === preview.summary_id)) return result;
  return [...result, displayRow(preview.summary_id, '', preview)];
}

export interface CompressionReader {
  open: boolean;
  top: number;
  follow: boolean;
}
