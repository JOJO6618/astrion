// Temporary diagnostics for local builds. Persist through the existing client debug endpoint.
export const markdownStreamDebugEnabled = typeof window !== 'undefined' &&
  ['127.0.0.1', 'localhost', '[::1]'].includes(window.location.hostname);

export function markdownDebugConversationId(): string | undefined {
  const path = window.location.pathname.split('/').pop() || '';
  return /^(?:conv_)?(?:\d{8}_\d{6}_\d{3}|(?:import|asta_dispatch)_[a-f0-9]{32})$/.test(path)
    ? `conv_${path.replace(/^conv_/, '')}`
    : undefined;
}

export function markdownSourceShape(text: string) {
  return {
    chars: text.length,
    newlines: (text.match(/\n/g) || []).length,
    escapedNewlines: (text.match(/\\n/g) || []).length,
    fences: (text.match(/^[\t ]*(?:`{3,}|~{3,})/gm) || []).length,
    quotes: (text.match(/^[\t ]*>/gm) || []).length
  };
}

type TraceEntry = Record<string, unknown>;
const pending: TraceEntry[] = [];
const lastSamples = new Map<string, { shape: string; size: number; at: number }>();
const batchInterval = 7200; // The debug endpoint allows 10 writes per minute.
let timer: number | undefined;
let nextSendAt = 0;
let sequence = 0;
let dropped = 0;

function scheduleFlush() {
  if (timer !== undefined || !pending.length) return;
  timer = window.setTimeout(flush, Math.max(300, nextSendAt - Date.now()));
}

async function flush() {
  nextSendAt = Date.now() + batchInterval;
  const batch = { event: 'markdown_stream', dropped, entries: [] as TraceEntry[] };
  while (pending.length) {
    batch.entries.push(pending[0]);
    if (JSON.stringify(batch).length > 3800) {
      batch.entries.pop();
      if (batch.entries.length) break;
      pending.shift();
      batch.dropped++;
      continue;
    }
    pending.shift();
  }
  const body = JSON.stringify(batch);
  dropped = 0;
  try {
    const response = await fetch('/api/client_debug_log', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body
    });
    if (!response.ok) console.warn(`[markdown-stream] Log write returned HTTP ${response.status}`);
  } catch {
    console.warn('[markdown-stream] Could not write the diagnostic batch');
  } finally {
    timer = undefined;
    scheduleFlush();
  }
}

export function markdownStreamDebugLog(
  stage: string,
  identity: { conversationId?: string; responseId?: string; blockId?: string },
  text: string,
  streaming: boolean,
  detail: TraceEntry = {},
  transition = ''
) {
  if (!markdownStreamDebugEnabled) return;
  const conversationId = identity.conversationId || markdownDebugConversationId();
  if (!conversationId) return;
  const source = markdownSourceShape(text);
  const key = JSON.stringify([stage, conversationId, identity.responseId, identity.blockId]);
  const shape = JSON.stringify([streaming, source.fences, source.quotes, source.escapedNewlines, transition]);
  const now = Date.now();
  const previous = lastSamples.get(key);
  if (previous?.shape === shape && (previous.size === source.chars || now - previous.at < 1500)) return;
  lastSamples.delete(key);
  lastSamples.set(key, { shape, size: source.chars, at: now });
  if (lastSamples.size > 160) lastSamples.delete(lastSamples.keys().next().value!);

  const entry = { seq: ++sequence, clientTs: now, stage, ...identity, conversationId, streaming, source, ...detail };
  console.info(`[markdown-stream] ${JSON.stringify(entry)}`);
  if (pending.length === 48) {
    pending.shift();
    dropped++;
  }
  pending.push(entry);
  scheduleFlush();
}
