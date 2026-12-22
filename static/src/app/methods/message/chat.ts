// @ts-nocheck
import { t } from '@/locales';
import { useTaskStore } from '../../../stores/task';
import { ownsConversationSession } from '../conversation/session';
import { ensureMessageSession, createOwnedMessageTask } from './send';

export const chatMethods = {
  async clearChat() {
    const session = ensureMessageSession(this);
    const confirmed = await this.confirmAction({
      title: t('appMessages.clearChatTitle'),
      message: t('appMessages.clearChatConfirmMessage'),
      confirmText: t('appMessages.clearChatConfirmText'),
      cancelText: t('common.cancel')
    });
    if (confirmed && ownsConversationSession(this, session)) {
      await this.executeSystemCommand('/clear', { showToast: false });
    }
  },
  async compressConversation() {
    if (!this.currentConversationId) return;

    if (this.compressionActiveForCurrentConversation || this.stopRequested) {
      return;
    }
    const conversationId = this.currentConversationId;
    const session = ensureMessageSession(this);
    const owns = () => ownsConversationSession(this, session);
    let accepted = false;
    this.compressing = true;
    this.compressionInProgress = true;
    this.compressionConversationId = this.currentConversationId;
    this.compressionMode = 'manual';
    this.compressionStage = 'requesting';
    this.compressionError = '';
    this.compressionPreview = null;

    try {
      const response = await fetch(`/api/conversations/${conversationId}/compress`, {
        method: 'POST',
        signal: session.controller.signal
      });

      const result = await response.json();
      if (!owns()) return;

      if (response.ok && result.success && result.data?.task_id) {
        accepted = true;
        // 压缩可能已经推进甚至完成，迟到的受理响应不得回退阶段。
        if (this.compressionStage === 'requesting' && result.data.compression) {
          this.handleCompressionState(result.data.compression);
        }
        if (result.data.queued) {
          // 已有任务继续原游标，不能从 0 重放它的工具和文字。
          if (useTaskStore().currentTaskId !== result.data.task_id) {
            await this.refreshConversationSnapshot();
          }
        } else {
          this.taskInProgress = true;
          this.stopRequested = false;
          useTaskStore().attachSnapshot(result.data, 0, (event: any) => {
            if (owns()) this.handleTaskEvent(event);
          });
        }
        await this.refreshRunningWorkspaceTasks?.();
      } else {
        this.compressionError =
          result.message || result.error || t('appMessages.compressionFailed');
      }
    } catch (error) {
      if (!owns()) return;
      console.error('压缩对话异常:', error);
      this.compressionError = error.message || t('common.retryLater');
    } finally {
      if (owns()) this.compressing = false;
      // 受理成功后由任务事件结束压缩状态；切换对话不接管原对话。
      if (!accepted && owns() && this.compressionStage === 'requesting') {
        this.handleCompressionState({
          conversation_id: conversationId,
          in_progress: false,
          error: this.compressionError
        });
      }
    }
  },
  async sendAutoUserMessage(text) {
    const message = (text || '').trim();
    if (!message || !this.isConnected) {
      return false;
    }
    const session = ensureMessageSession(this);
    const owns = () => ownsConversationSession(this, session);
    this.taskInProgress = true;
    const optimisticUser = this.chatAddUserMessage(message, [], [], [], 'user');
    this.chatStartAssistantMessage();
    this.stopRequested = false;
    if (typeof this.monitorShowPendingReply === 'function') {
      this.monitorShowPendingReply();
    }
    try {
      const created = await createOwnedMessageTask(
        this,
        session,
        optimisticUser,
        message,
        [],
        [],
        this.currentConversationId
      );
      if (!created || !owns()) return false;
    } catch (error) {
      if (!owns()) return false;
      console.error('[Message] 自动消息创建任务失败:', error);
      this.uiPushToast({
        title: t('appMessages.sendFailedTitle'),
        message: error?.message || t('appMessages.createTaskFailedMessage'),
        type: 'error'
      });
      this.streamingMessage = false;
      this.taskInProgress = false;
      if (typeof this.cleanupTrailingEmptyAssistantPlaceholder === 'function') {
        this.cleanupTrailingEmptyAssistantPlaceholder('auto_create_task_failed');
      }
      if (typeof this.forceUnlockMonitor === 'function') {
        this.forceUnlockMonitor('auto_create_task_failed');
      }
      return false;
    }
    if (this.autoScrollEnabled) {
      this.scrollToBottom();
    }
    this.autoResizeInput();
    setTimeout(() => {
      if (owns()) {
        this.updateCurrentContextTokens();
      }
    }, 1000);
    return true;
  },
  autoResizeInput() {
    this.$nextTick(() => {
      const textarea = this.getComposerElement('stadiumInput');
      if (!textarea || !(textarea instanceof HTMLTextAreaElement)) {
        return;
      }
      const previousHeight = textarea.offsetHeight;
      textarea.style.height = 'auto';
      const computedStyle = window.getComputedStyle(textarea);
      const lineHeight = parseFloat(computedStyle.lineHeight || '20') || 20;
      const maxHeight = lineHeight * 6;
      const targetHeight = Math.min(textarea.scrollHeight, maxHeight);
      this.inputSetLineCount(Math.max(1, Math.round(targetHeight / lineHeight)));
      this.inputSetMultiline(targetHeight > lineHeight * 1.4);
      if (Math.abs(targetHeight - previousHeight) <= 0.5) {
        textarea.style.height = `${targetHeight}px`;
        return;
      }
      textarea.style.height = `${previousHeight}px`;
      void textarea.offsetHeight;
      requestAnimationFrame(() => {
        textarea.style.height = `${targetHeight}px`;
      });
    });
  }
};
