// @ts-nocheck
import { debugLog, traceLog } from './methods/common';
import { useConversationStore } from '../stores/conversation';
import { useConversationStorageMigrationStore } from '@/stores/conversationStorageMigration';
import { useQuickDockStore } from '../stores/quickDock';
import { usePreviewStore } from '../stores/preview';
import { useFileStore } from '../stores/file';
import { currentConversationSession } from './methods/conversation/session';
import { rememberRemoteConversation } from '@/utils/remoteBrowser';

export const watchers = {
  selectedFiles: {
    deep: true,
    handler() {
      this.scheduleComposerDraftPersist?.();
    }
  },
  selectedImages: {
    deep: true,
    handler() {
      this.scheduleComposerDraftPersist?.();
    }
  },
  selectedVideos: {
    deep: true,
    handler() {
      this.scheduleComposerDraftPersist?.();
    }
  },
  inputMessage() {
    this.autoResizeInput();
    if (typeof this.scheduleComposerDraftPersist === 'function') {
      this.scheduleComposerDraftPersist('watch-input-message');
    }
  },
  conversationBlank() {
    this.refreshBlankHeroState();
  },
  currentConversationId: {
    immediate: false,
    handler(newValue, oldValue) {
      // 【合并自原同名函数 watcher】对象字面量中两个 currentConversationId
      // 键会互相覆盖（后者覆盖前者），原函数版 watcher 从未生效，导致
      // /new 页面残留上一对话的快捷窗口待办。逻辑合并到此处统一执行。
      if (newValue !== oldValue) {
        rememberRemoteConversation(
          'agent',
          newValue,
          currentConversationSession(this)?.workspaceId || this.currentHostWorkspaceId
        );
        if (this.versioningDialogOpen) this.closeVersioningDialog();
        // 同步到 conversationStore（QuickDock 等组件监听 store 侧的 id）
        useConversationStore().setCurrentConversationId(newValue || null);
        if (!newValue) {
          const session = currentConversationSession(this);
          if (
            session?.conversationId &&
            !this.historyLoading &&
            !useConversationStorageMigrationStore().blockedAgent
          )
            this.leaveConversationView();
        }
        const quickDock = useQuickDockStore();
        // 关闭详情/预览/菜单等瞬态（必须立即）
        quickDock.resetTransient();
        usePreviewStore().resetTransient();
        if (!newValue) {
          // /new 等无对话场景：不会有 bootstrap 回填，立即清空让列折叠
          quickDock.setEditedFiles([]);
          usePreviewStore().setTargets([]);
          useFileStore().setTodoList(null);
        }
        // 切到另一对话：不清列表 —— 旧内容短暂保留，由 bootstrap/fetch 回填自然覆盖；
        // 新对话无内容时窗口在回填后才消失，避免列「先收起再展开」的闪烁。
      }
      debugLog('currentConversationId 变化', {
        oldValue,
        newValue
      });
      traceLog('watch:currentConversationId', {
        oldValue,
        newValue,
        historyLoading: this.historyLoading,
        historyLoadingFor: this.historyLoadingFor
      });
      this.refreshBlankHeroState();
      this.logMessageState('watch:currentConversationId', {
        oldValue,
        newValue
      });
      // Navigation commits scoped input and owns auxiliary HTTP refreshes.
      if (!newValue || typeof newValue !== 'string' || newValue.startsWith('temp_')) {
        this.versioningEnabled = false;
        this.versioningTrackingMode = 'conversation_only';
        return;
      }
      // Keep this watcher local: no second draft, mode, version or token request.
    }
  },
  fileTree: {
    immediate: true,
    handler(newValue) {
      this.monitorSyncDesktop(newValue);
    }
  }
};
