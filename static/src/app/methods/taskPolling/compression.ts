// @ts-nocheck
import { debugLog } from '../common';

export const compressionMethods = {
  handleCompressionState(data: any, snapshot = false) {
    if (!data || data.conversation_id !== this.currentConversationId) return;
    this.compressionInProgress = !!data.in_progress;
    this.compressionConversationId = this.compressionInProgress ? data.conversation_id : null;
    this.compressionMode = data.mode || '';
    this.compressionStage = data.stage || '';
    this.compressionError = data.error || '';
    if (!this.compressionInProgress) {
      // A successful handoff stays in place until bootstrap atomically replaces it.
      if (snapshot || !this.compressionPreview?.done) this.compressionPreview = null;
      return;
    }
    const summaryId = data.stream?.summary_id || data.summary_id;
    if (!summaryId) return;
    this.compressionPreview = {
      conversation_id: data.conversation_id,
      summary_id: summaryId,
      stage: data.stage,
      enter: !snapshot && this.compressionPreview?.summary_id !== summaryId,
      text: data.stream?.text || '',
      retry: data.stream?.retry || 0,
      max_retries: data.stream?.max_retries || 0,
      retry_waiting: !!data.stream?.retry_waiting
    };
  },
  handleCompressionUpdate(kind: string, data: any) {
    const preview = this.compressionPreview;
    if (
      !preview ||
      preview.done ||
      preview.summary_id !== data.summary_id ||
      data.conversation_id !== this.currentConversationId
    )
      return;
    if (kind === 'compression_retry') {
      preview.text = '';
      preview.retry = data.attempt;
      preview.max_retries = data.max_attempts - 1;
      preview.retry_waiting = true;
    } else {
      preview.retry_waiting = false;
      preview.text += data.text;
    }
  },
  handleCompressionFinished(data: any) {
    if (data?.conversation_id !== this.currentConversationId) return;
    if (data.summary_id) {
      this.compressionPreview = {
        conversation_id: data.conversation_id,
        summary_id: data.summary_id,
        text: data.summary_text,
        done: true
      };
    }
    this.handleCompressionState({ conversation_id: data.conversation_id, in_progress: false });
    // Compression committed a new history prefix. Continue at its snapshot cursor.
    Promise.resolve(this.refreshConversationSnapshot()).catch((error) => {
      debugLog('[TaskPolling] compression snapshot unavailable', String(error));
    });
  }
};
