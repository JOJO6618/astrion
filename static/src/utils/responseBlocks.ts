/** Stable response block identity shared by live events and durable history. */
export function responseBlockActions(message: any): any[] | null {
  if (!Array.isArray(message.display_blocks)) return null;
  return message.display_blocks.map((block: any) => ({
    id: block.id,
    blockId: block.id,
    contentBlockId: block.id,
    fileOrigin: block.file_origin,
    blockOrder: block.order,
    type: block.type,
    content: block.content || '',
    responseMessageId: message.message_id,
    thinkingGeneration: block.id,
    thinkingSummary: block.thinking_summary?.text || '',
    thinkingSummaryRevision: block.thinking_summary?.revision || 0,
    streaming: false,
    collapsed: true,
    modelKey: message.metadata?.model_key || null
  }));
}

export const hasCompletedShowHtmlBlock = (content?: string | null) =>
  !!content && /<show_html\b[\s\S]*?<\/show_html>/i.test(content);

/** Route new events by block, including late updates to already closed blocks. */
export function applyResponseBlock(
  message: any,
  data: any,
  kind: 'thinking' | 'text',
  phase: 'start' | 'chunk' | 'end',
  index = 0
) {
  const id = data.block_id;
  let parts = message.actions.filter((action: any) => action.contentBlockId === id);
  let action = parts[parts.length - 1];
  if (!action && phase !== 'end') {
    action = {
      id,
      blockId: id,
      contentBlockId: id,
      fileOrigin: data.file_origin,
      type: kind,
      content: '',
      responseMessageId: data.response_message_id,
      thinkingGeneration: data.thinking_generation || id,
      blockOrder: data.block_order ?? index,
      timestamp: Date.now(),
      streaming: data.streaming !== false
    };
    const insertion = message.actions.findIndex(
      (item: any) =>
        item.responseMessageId === data.response_message_id &&
        Number.isFinite(item.blockOrder) &&
        item.blockOrder > action.blockOrder
    );
    if (insertion < 0) message.actions.push(action);
    else message.actions.splice(insertion, 0, action);
    parts = [action];
    if (data.streaming !== false && insertion < 0) {
      // Vue proxies array entries, so compare block IDs when closing earlier blocks.
      for (const item of message.actions) {
        if (item.contentBlockId !== id && (item.type === 'text' || item.type === 'thinking')) {
          item.streaming = false;
        }
      }
      message.activeContentBlockId = id;
    }
  }
  if (!action) return null;
  const isActive =
    message.activeContentBlockId === id ||
    (!message.activeContentBlockId &&
      (action.streaming || (action.frozenByShowHtml && message.currentStreamingType === 'text')) &&
      !message.actions.some((item: any) => item.contentBlockId !== id && item.streaming));
  if (phase === 'chunk') {
    if (kind === 'text' && action.frozenByShowHtml) {
      const previous = action;
      action = {
        ...previous,
        id: `${id}:part:${parts.length}`,
        content: '',
        streaming: isActive,
        frozenByShowHtml: false,
        continuation: true
      };
      message.actions.splice(message.actions.indexOf(previous) + 1, 0, action);
      parts.push(action);
    }
    action.content += data.content || '';
    if (kind === 'text' && hasCompletedShowHtmlBlock(action.content)) {
      action.streaming = false;
      action.frozenByShowHtml = true;
    }
  }
  if (phase === 'end') {
    // Completed HTML cards keep their own text; the provider's whole block
    // must never be copied into the last continuation card.
    if (typeof data.full_content === 'string') replaceContentParts(parts, data.full_content);
    for (const part of parts) part.streaming = false;
  }
  if (isActive) {
    message.currentStreamingType = phase === 'end' ? null : kind;
    message.activeThinkingId = kind === 'thinking' && phase !== 'end' ? action.id : null;
    message.streamingThinking = kind === 'thinking' && phase !== 'end' ? action.content : '';
    message.streamingText =
      kind === 'text' && phase !== 'end' ? parts.map((part: any) => part.content).join('') : '';
    if (phase === 'end') message.activeContentBlockId = null;
  }
  message.awaitingFirstContent = false;
  message.generatingLabel = '';
  return { action, isActive };
}

function replaceContentParts(parts: any[], text: string) {
  const old = Array.from(parts.map((part) => part.content).join(''));
  const next = Array.from(text);
  let prefix = 0,
    suffix = 0;
  while (prefix < old.length && prefix < next.length && old[prefix] === next[prefix]) prefix++;
  if (prefix === old.length && prefix === next.length) return;
  while (
    suffix < old.length - prefix &&
    suffix < next.length - prefix &&
    old[old.length - suffix - 1] === next[next.length - suffix - 1]
  )
    suffix++;
  let position = 0,
    inserted = false;
  parts.forEach((part, index) => {
    const start = position;
    position += Array.from(part.content).length;
    let content = old.slice(start, Math.max(start, Math.min(position, prefix))).join('');
    if (!inserted && (position > prefix || index === parts.length - 1)) {
      content += next.slice(prefix, next.length - suffix).join('');
      inserted = true;
    }
    if (position > old.length - suffix)
      content += old.slice(Math.max(start, old.length - suffix), position).join('');
    part.content = content;
  });
}

export function applyResponseSummary(messages: any[], data: any) {
  for (const message of messages) {
    const action = (message.actions || []).find(
      (item: any) =>
        item.type === 'thinking' &&
        item.responseMessageId === data.response_message_id &&
        item.thinkingGeneration === data.generation &&
        (!data.block_id || (item.contentBlockId || item.blockId || item.id) === data.block_id)
    );
    if (action && data.revision > (action.thinkingSummaryRevision || 0)) {
      action.thinkingSummary = data.summary;
      action.thinkingSummaryRevision = data.revision;
      return;
    }
  }
}
