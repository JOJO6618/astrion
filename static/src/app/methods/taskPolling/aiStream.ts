// @ts-nocheck
import { debugLog } from '../common';
import { t } from '@/locales';
import { currentConversationSession, ownsConversationSession } from '../conversation/session';
import { applyResponseBlock, applyResponseSummary } from '@/utils/responseBlocks';
import { markdownStreamDebugLog } from '@/utils/markdownStreamDebug';

function handleOrderedBlock(host, data, index, kind, phase) {
  if (!data?.block_id) return false;
  let message = host.messages.find((msg) =>
    (msg.actions || []).some(
      (action) =>
        action.contentBlockId === data.block_id &&
        action.responseMessageId === data.response_message_id
    )
  );
  if (!message) {
    trackStreamAttempt(host, data, index);
    message = host.messages[host.currentMessageIndex];
  }
  if (Array.isArray(data.citations))
    message.metadata = { ...(message.metadata || {}), citations: data.citations };
  const result = applyResponseBlock(message, data, kind, phase, index);
  if (!result) return true;
  const { action, isActive } = result;
  if (kind === 'text') {
    markdownStreamDebugLog('agent_event', {
      conversationId: data.conversation_id || host.currentConversationId,
      responseId: data.response_message_id,
      blockId: action.id
    }, action.content, !!action.streaming, {
      phase,
      eventIndex: index,
      deltaChars: typeof data.content === 'string' ? data.content.length : undefined,
      finalChars: typeof data.full_content === 'string' ? data.full_content.length : undefined,
      active: isActive
    }, phase);
  }
  if (kind === 'thinking') {
    if (phase === 'start' && isActive) {
      host.chatExpandBlock(action.blockId);
      host.chatSetThinkingLock(action.blockId, true);
    }
    if (phase === 'end') {
      host.chatSetThinkingLock(action.blockId, false);
      const session = currentConversationSession(host);
      setTimeout(() => {
        if (session && ownsConversationSession(host, session)) {
          host.chatCollapseBlock(action.blockId);
          host.$forceUpdate();
        }
      }, 1000);
    }
    // 普通对话的思考框是纯文本 + max-height:240px：内容超过 240px 后元素自身尺寸
    // 不再变化，内部跟随引擎的 ResizeObserver 感知不到增长，必须每个 chunk 显式
    // 请求内部追底（旧 handleThinkingChunk 的同类调用被有序块分支绕过了）。
    if (phase === 'chunk') host.scrollThinkingToBottom(action.blockId);
    if (isActive && phase !== 'end') host.monitorShowThinking();
  } else if (isActive && phase === 'chunk') {
    const speech = (data.content || '').replace(/\r/g, '');
    if (speech) host.monitorShowSpeech(speech);
  }
  if (isActive && phase === 'end') host.monitorEndModelOutput();
  host.$forceUpdate();
  if (isActive) host.conditionalScrollToBottom();
  return true;
}

export function trackStreamAttempt(host: any, data: any, idx: number) {
  const msg = host.chatEnsureAssistantMessage();
  if (msg && data?.task_id && msg.taskId !== data.task_id) {
    msg.taskId = data.task_id;
    msg.id = `${data.task_id}:${idx}:assistant`;
  }
  const batch = host._summaryToolBatchId || '';
  if (msg && msg.streamAttemptBatchId !== batch) {
    msg.streamAttemptStart = msg.actions.length;
    msg.streamAttemptBatchId = batch;
  }
}

function identifyAction(host, action, data, idx, kind) {
  if (!action || !data?.task_id || !Number.isInteger(idx)) return;
  action.id = `${data.task_id}:${idx}:${kind}`;
  if (kind === 'thinking') {
    action.blockId = action.id;
    host.messages[host.currentMessageIndex].activeThinkingId = action.id;
  }
}

export const aiStreamMethods = {
  handleApiRequestStart() {
    const msg = this.messages[this.currentMessageIndex];
    if (msg?.role === 'assistant') {
      msg.streamAttemptStart = msg.actions.length;
      msg.streamAttemptBatchId = this._summaryToolBatchId || '';
    }
  },
  handleAiMessageStart(data: any, eventIdx: number) {
    let msg = this.messages[this.messages.length - 1];
    const ownsPlaceholder =
      msg?.role === 'assistant' &&
      msg.taskId === data.task_id &&
      msg.awaitingFirstContent &&
      !msg.actions?.length;
    if (!ownsPlaceholder) {
      this.monitorResetSpeech();
      this.chatStartAssistantMessage();
      msg = this.messages[this.messages.length - 1];
    }
    this.currentMessageIndex = this.messages.length - 1;
    msg.id = `${data.task_id}:${eventIdx}:assistant`;
    msg.taskId = data.task_id;
    msg.streamAttemptStart = msg.actions.length;
    msg.streamAttemptBatchId = this._summaryToolBatchId || '';
    msg.awaitingFirstContent = !msg.actions.length;
    // 保底语义：已有占位标签（发送时生成的随机趣味文案）时保留，仅缺失时兜底「思考中...」，
    // 避免首事件到达后把随机标签覆盖成固定文案。
    msg.generatingLabel = msg.awaitingFirstContent
      ? msg.generatingLabel || t('appTasks.thinkingLabel')
      : '';
    this.waitingForSubAgent = false;
    this.taskInProgress = true;
    this.stopRequested = false;
    this.streamingMessage = true;
    this.$forceUpdate();
    this.conditionalScrollToBottom();
  },
  handleThinkingStart(data: any, eventIdx: number) {
    if (this.runMode === 'fast' || this.thinkingMode === false) return;
    if (handleOrderedBlock(this, data, eventIdx, 'thinking', 'start')) return;
    trackStreamAttempt(this, data, eventIdx);
    const result = this.chatStartThinkingAction();
    identifyAction(this, result?.action, data, eventIdx, 'thinking');
    if (result?.action) {
      result.action.responseMessageId = data.response_message_id;
      result.action.thinkingGeneration = data.thinking_generation;
    }
    const blockId = result?.action?.blockId;
    if (blockId) {
      this.chatExpandBlock(blockId);
      this.chatSetThinkingLock(blockId, true);
    }
    this.monitorShowThinking();
    this.$forceUpdate();
    this.conditionalScrollToBottom();
  },
  handleThinkingChunk(data: any, eventIdx: number) {
    if (this.runMode === 'fast' || this.thinkingMode === false || !data?.content) return;
    if (handleOrderedBlock(this, data, eventIdx, 'thinking', 'chunk')) return;
    trackStreamAttempt(this, data, eventIdx);
    let action = this.chatAppendThinkingChunk(data.content);
    if (!action) {
      const result = this.chatStartThinkingAction();
      identifyAction(this, result?.action, data, eventIdx, 'thinking');
      action = this.chatAppendThinkingChunk(data.content);
    }
    if (action?.blockId) this.scrollThinkingToBottom(action.blockId);
    this.monitorShowThinking();
    this.$forceUpdate();
    this.conditionalScrollToBottom();
  },
  handleThinkingSummary(data: any) {
    applyResponseSummary(this.messages, data);
    this.$forceUpdate();
  },
  handleThinkingEnd(data: any) {
    if (this.runMode === 'fast' || this.thinkingMode === false) return;
    if (handleOrderedBlock(this, data, 0, 'thinking', 'end')) return;
    const blockId = this.chatCompleteThinkingAction(data?.full_content);
    if (blockId) {
      this.chatSetThinkingLock(blockId, false);
      const session = currentConversationSession(this);
      setTimeout(() => {
        if (!session || !ownsConversationSession(this, session)) return;
        this.chatCollapseBlock(blockId);
        this.$forceUpdate();
      }, 1000);
      this.scrollThinkingToBottom(blockId);
    }
    this.$forceUpdate();
    this.monitorEndModelOutput();
  },
  handleTextStart(data: any, eventIdx: number) {
    if (handleOrderedBlock(this, data, eventIdx, 'text', 'start')) return;
    trackStreamAttempt(this, data, eventIdx);
    identifyAction(this, this.chatStartTextAction(), data, eventIdx, 'text');
    this.$forceUpdate();
  },
  handleTextChunk(data: any, eventIdx: number) {
    if (typeof data?.content !== 'string' || !data.content.length) return;
    if (handleOrderedBlock(this, data, eventIdx, 'text', 'chunk')) return;
    trackStreamAttempt(this, data, eventIdx);
    const msg = this.messages[this.currentMessageIndex];
    const previous = msg?.actions?.[msg.actions.length - 1];
    const action = this.chatAppendTextChunk(data.content);
    if (action && action !== previous) identifyAction(this, action, data, eventIdx, 'text');
    this.$forceUpdate();
    this.conditionalScrollToBottom();
    const speech = data.content.replace(/\r/g, '');
    if (speech) this.monitorShowSpeech(speech);
  },
  handleTextEnd(data: any) {
    if (handleOrderedBlock(this, data, 0, 'text', 'end')) return;
    this.chatCompleteTextAction(data?.full_content);
    this.$forceUpdate();
    this.monitorEndModelOutput();
  },
  handleStreamReset(data: any) {
    debugLog('[TaskPolling] stream attempt reset');
    const attempt = Number(data?.attempt) || 0;
    const max = Number(data?.max_attempts) || 0;
    const guidance = data?.reason === 'guidance';
    const label = guidance
      ? t('appTasks.streamApplyingGuidance')
      : attempt && max
        ? t('appTasks.streamRetrying', { attempt, max })
        : t('appTasks.streamRetryingGeneric');
    const removed =
      guidance && data?.has_output === false ? [] : this.chatResetStreamingAttemptActions(label);
    for (const action of removed) {
      for (const [alias, stored] of this.preparingTools || []) {
        if (stored === action) this.preparingTools.delete(alias);
      }
      if (action.type === 'tool') this.toolUnregisterAction?.(action);
    }
    this.streamingMessage = true;
    this.taskInProgress = true;
    this.apiRequestPending = false;
    this.chatClearThinkingLocks?.();
    this.monitorEndModelOutput();
    this.$forceUpdate();
  }
};
