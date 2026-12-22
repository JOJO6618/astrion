// @ts-nocheck
import { responseJson } from '@/utils/remoteResponse';
import { debugLog } from '../common';
import { parseSystemNoticeLabel } from '../ui/shared';
import { displayMessageTime } from './display';
import { conversationTitleDeadline } from '@/composables/useConversationTitle';
import { prepareGeneratingLabels } from '@/utils/generatingLabel';
import { useTaskStore } from '../../../stores/task';
import { useQuickDockStore } from '../../../stores/quickDock';
import { usePreviewStore } from '../../../stores/preview';
import { useConversationStore } from '../../../stores/conversation';
import {
  requiresConversationMigration,
  useConversationStorageMigrationStore
} from '../../../stores/conversationStorageMigration';
import { useWorkflowStore } from '../../../stores/workflow';
import { useConversationTabsStore } from '../../../stores/conversationTabs';
import { useFileStore } from '../../../stores/file';
import { useResourceStore } from '../../../stores/resource';
import { useGitWorktreeStore } from '@/stores/gitWorktree';
import { commitWorkspaceIdentity } from '../ui/workspaceNavigation';
import { needsHumanDecision, normalizeApproval } from '@/components/input/approvalModel';
import { bindAuxiliaryConversationHost } from '../auxiliaryOwnership';
import { workspaceScopedFetch as fetch } from '../workspaceRequestScope';
import {
  beginConversationSession,
  currentConversationSession,
  leaveConversationSession,
  ownsConversationSession
} from './session';

const snapshotRequests = new WeakMap<object, object>();

export const bootstrapMethods = {
  beginConversationView(conversationId, workspaceId = '') {
    const session = beginConversationSession(
      this,
      conversationId,
      workspaceId || this.currentHostWorkspaceId || ''
    );
    bindAuxiliaryConversationHost(this);
    this.conversationOpeningFailed = false;
    // Retire the subscription at commit, while the previous view stays frozen.
    this.historyLoading = true;
    this.historyLoadingFor = conversationId;
    return session;
  },
  leaveConversationView() {
    leaveConversationSession(this);
    useConversationStorageMigrationStore().blockedAgent = null;
    useTaskStore().clearTask();
    this.historyLoading = false;
    this.historyLoadingFor = null;
    this.conversationOpeningFailed = false;
    this.stopRunningStateReconcile?.();
  },
  async refreshConversationSnapshot() {
    const session = currentConversationSession(this);
    if (!session || !ownsConversationSession(this, session)) return;
    if (this.historyLoading || session.submission) return;
    const id = this.currentConversationId;
    if (!id || session.conversationId !== id) return;
    return this.enterConversation(id, {
      session,
      workspaceId: this.currentHostWorkspaceId || '',
      urlMode: 'none',
      source: 'sync'
    });
  },
  /** 老对话没有对话级阈值时，空闲补写一次快照（写入后不再随个人设置变动）。 */
  async ensureCompressLimitSnapshot(conversationId, running = {}) {
    if (!conversationId || running?.is_truly_active) return;
    const resource = useResourceStore();
    if (resource.compressLimitSource !== 'missing') return;
    this.compressLimitSnapshotPending ??= new Set();
    if (this.compressLimitSnapshotPending.has(conversationId)) return;
    this.compressLimitSnapshotPending.add(conversationId);
    try {
      await (window as any).ensureCsrfToken?.();
      const response = await fetch('/api/conversation/compress-limit', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        credentials: 'same-origin',
        body: JSON.stringify({ conversation_id: conversationId })
      });
      const value = await responseJson(response);
      if (value?.success && value.data && this.currentConversationId === conversationId) {
        resource.setCompressLimit(
          value.data.compress_limit_tokens,
          value.data.compress_limit_source
        );
      }
    } catch {
      // 补写失败不阻塞对话加载，下次打开再试
    } finally {
      this.compressLimitSnapshotPending.delete(conversationId);
    }
  },
  async enterConversation(conversationId, options = {}) {
    const { workspaceId = '', urlMode = 'push', preserveListPosition = false } = options;
    const session = options.session || this.beginConversationView(conversationId, workspaceId);
    const syncing = options.source === 'sync';
    if (!ownsConversationSession(this, session) || (syncing && session.submission)) {
      return { success: false, superseded: true };
    }
    const request = {};
    const submissionVersion = session.submissionVersion;
    const titleWaitAtRequest = this.conversationTitleWaitUntil;
    snapshotRequests.set(this, request);
    const ownsRequest = () =>
      ownsConversationSession(this, session) && snapshotRequests.get(this) === request;
    const owns = () =>
      ownsRequest() &&
      (!syncing || (!session.submission && session.submissionVersion === submissionVersion));
    this.historyLoading = true;
    // Background reconciliation and navigation recovery keep the committed view visible.
    this.historyLoadingFor =
      syncing || options.source === 'navigation-recovery' ? null : conversationId;
    const wsQuery = workspaceId ? `?workspace_id=${encodeURIComponent(workspaceId)}` : '';
    try {
      const [response, prepared] = await Promise.all([
        fetch(`/api/conversations/${conversationId}/bootstrap${wsQuery}`, {
          signal: session.controller.signal
        }),
        options.navigationReady || Promise.resolve([])
      ]);
      const result = await responseJson(response);
      if (!owns()) return { success: false, superseded: true };
      const migration = useConversationStorageMigrationStore();
      if (requiresConversationMigration(response.status, result.code)) {
        if (options.navigationReady) commitWorkspaceIdentity(this, workspaceId, prepared[0]);
        useTaskStore().clearTask();
        this.stopRunningStateReconcile?.();
        this.clearLocalTaskUiState?.(`migration-required:${conversationId}`);
        this.messages = [];
        this.currentConversationId = null;
        this.currentConversationTitle = '';
        this.conversationTitleWaitUntil = 0;
        migration.blockedAgent = { id: conversationId, workspaceId: session.workspaceId };
        if (urlMode === 'push') {
          history.pushState(
            { conversationId, workspaceId: session.workspaceId },
            '',
            `/${this.stripConversationPrefix(conversationId)}`
          );
        }
        return { success: false, migrationRequired: true };
      }
      if (!response.ok || !result.success) return result;
      migration.blockedAgent = null;
      const data = result.data || {};
      const meta = data.meta || {};
      const normalizedId = data.conversation_id || conversationId;
      const display = data.display || {};
      const historyState = this.buildHistoryState(
        Array.isArray(data.messages) ? data.messages : [],
        normalizedId
      );
      const live = Array.isArray(display.messages) ? display.messages : [];
      prepareGeneratingLabels(live, this.messages);
      for (const message of live) {
        if (message.role === 'user') {
          message.created_at = displayMessageTime(message.created_at ?? message.timestamp);
        }
        for (const action of message.actions || []) {
          if (action.type === 'system') action.content = parseSystemNoticeLabel(action.content);
        }
      }
      const messages = [...historyState.messages, ...live];
      const preserveInteraction = syncing && this.currentConversationId === normalizedId;
      // Keep the existing subscription while fetching; replace it only at commit.
      useTaskStore().clearTask();
      this.clearLocalTaskUiState?.(`snapshot:${normalizedId}`);
      session.conversationId = normalizedId;
      if (options.navigationReady) {
        if (this.composerDraftDirty) {
          void this.persistComposerDraftNow({ reason: 'navigation-edits', keepalive: true }).catch(
            () => {}
          );
        }
        commitWorkspaceIdentity(this, data.workspace_id || workspaceId, {
          ...prepared[0],
          ...data.workspace
        });
        this.applyComposerDraftState(prepared[1], data.workspace_id || workspaceId, session);
      }
      if (meta.run_mode) {
        this.runMode = meta.run_mode === 'deep' ? 'thinking' : meta.run_mode;
        this.thinkingMode =
          typeof meta.thinking_mode === 'boolean' ? meta.thinking_mode : this.runMode !== 'fast';
      }
      this.modelSet(meta.model_key || '');
      if (meta.work_mode) this.currentWorkMode = meta.work_mode;
      if (meta.permission_mode) this.currentPermissionMode = meta.permission_mode;
      if (meta.execution_mode) this.currentExecutionMode = meta.execution_mode;
      if (meta.network_permission) this.currentNetworkPermission = meta.network_permission;
      const pendingModes = meta.pending_runtime_modes || {};
      this.pendingPermissionMode = pendingModes.permission_mode || '';
      this.pendingExecutionMode = pendingModes.execution_mode || '';
      this.pendingNetworkPermission = pendingModes.network_permission || '';
      if (typeof meta.execution_mode_enabled === 'boolean')
        this.executionModeEnabled = meta.execution_mode_enabled;
      if (typeof meta.network_permission_enabled === 'boolean')
        this.networkPermissionEnabled = meta.network_permission_enabled;
      this.reasoningEffort =
        typeof meta.reasoning_effort === 'string' ? meta.reasoning_effort : null;
      this.ultraSelected = meta.ultra_selected === true;
      this.chatgptFastMode = meta.chatgpt_fast_mode === true;
      this.chatgptFastModeSaving = false;
      this.currentConversationId = normalizedId;
      useConversationStore().setCurrentConversationId(normalizedId);
      useGitWorktreeStore().hydrate(meta, normalizedId, String(this.currentHostWorkspaceId || ''));
      this.projectGitSummary = null;
      this.messages = messages;
      this.conversationHasImages = historyState.hasImages || live.some((m) => m.images?.length);
      this.conversationHasVideos = historyState.hasVideos || live.some((m) => m.videos?.length);
      this.currentMessageIndex =
        messages.length && messages[messages.length - 1].role === 'assistant'
          ? messages.length - 1
          : -1;
      const titleConfirmedSinceRequest =
        preserveInteraction && titleWaitAtRequest && !this.conversationTitleWaitUntil;
      if (meta.title_locked || !titleConfirmedSinceRequest) {
        this.conversationTitleWaitUntil =
          meta.title_locked === false && meta.messages_count > 0
            ? conversationTitleDeadline(meta.created_at)
            : 0;
        this.currentConversationTitle = meta.title || '';
        this.applyConversationTitleUpdate?.(normalizedId, meta.title || '', 'snapshot');
      }
      this.hydrateRuntimeDisplay(display, data.running || {}, preserveInteraction);
      useWorkflowStore().setWorkflow(null, false);
      // The prepared draft is already bound. Recover in this commit, before retiring the request.
      if (options.navigationReady || syncing) {
        this.recoverRuntimeMessagesToDraft?.(data.runtime_queue?.messages || []);
      } else {
        this.pendingDraftRecoveryMessages = data.runtime_queue?.messages || [];
      }
      this.handleCompressionState(
        data.compression || { conversation_id: normalizedId, in_progress: false },
        true
      );
      const quickDock = useQuickDockStore();
      quickDock.setEditedFiles(data.edited_files || []);
      useFileStore().setTodoList(data.todo_list || null);
      useResourceStore().setCurrentContextTokens(Number(data.current_context_tokens || 0));
      useResourceStore().setContextBaselineTokens(Number(data.context_baseline_tokens || 0));
      useResourceStore().setCompressLimit(
        Number(data.compress_limit_tokens || 0) || null,
        String(data.compress_limit_source || 'missing')
      );
      this.ensureCompressLimitSnapshot?.(normalizedId, data.running || {});
      usePreviewStore().setRuntime(data.preview_base, data.preview_token);
      usePreviewStore().setTargets(data.preview_targets || [], false);
      if (!preserveListPosition) this.promoteConversationToTop(normalizedId);
      if (urlMode !== 'none') {
        history[urlMode === 'replace' ? 'replaceState' : 'pushState'](
          { conversationId: normalizedId },
          '',
          `/${this.stripConversationPrefix(normalizedId)}${
            useConversationTabsStore().enabled
              ? `?workspace_id=${encodeURIComponent(session.workspaceId)}`
              : ''
          }`
        );
      }
      // Reveal the snapshot's panel content in the same render as the history.
      if (this.historyLoadingFor) quickDock.settleInitialContent();
      this.historyLoading = false;
      this.historyLoadingFor = null;
      this.refreshBlankHeroState();
      const task = display.task;
      if (task && ['pending', 'running', 'cancel_requested'].includes(task.status)) {
        useTaskStore().attachSnapshot(task, display.next_event_idx || 0, (event) => {
          if (ownsConversationSession(this, session)) this.handleTaskEvent(event);
        });
      }
      this.startRunningStateReconcile();
      if (meta.title_pending || this.isPlaceholderConversationTitle?.(meta.title || '')) {
        this.scheduleGeneratedTitleRefresh?.('snapshot', { conversationId: normalizedId });
      }
      // Scroll and auxiliary panels never hold up the snapshot or live subscription.
      this.$nextTick(() => {
        if (!ownsConversationSession(this, session)) return;
        if (preserveInteraction) this.conditionalScrollToBottom?.();
        else this.scrollHistoryToBottomInstant();
      });
      void this.fetchConversationWorkflow(normalizedId, session);
      // Display refreshes never create/activate tabs. Only navigation commands own that state.
      return { success: true, title: meta.title || '', conversation_id: normalizedId };
    } catch (error) {
      if (!owns() || error?.name === 'AbortError') return { success: false, superseded: true };
      throw error;
    } finally {
      if (ownsRequest()) {
        snapshotRequests.delete(this);
        this.historyLoading = false;
        this.historyLoadingFor = null;
      }
    }
  },
  hydrateRuntimeDisplay(display, running, preserveInteraction = false) {
    const state = display.state || {};
    const previousApprovalIds = new Set(
      (this.pendingToolApprovals || []).map((item) => item.approval_id)
    );
    this.approvalSnapshotVersion += 1;
    this.resolvedToolApprovalIds = state.resolved_tool_approval_ids || [];
    this.pendingToolApprovals = (state.pending_tool_approvals || []).map((approval) =>
      normalizeApproval(approval, undefined, this.currentPermissionMode === 'auto_approval')
    );
    this.approvalReviewRecords = state.approval_review_records || [];
    this.pendingUserQuestions = state.pending_user_questions || [];
    this.pendingPlanApprovals = state.pending_plan_approvals || [];
    this.decidingApprovalIds = [];
    this.answeringUserQuestionIds = [];
    this.answeringPlanApprovalIds = [];
    if (this.approvalAutoCloseTimer) clearTimeout(this.approvalAutoCloseTimer);
    this.approvalAutoCloseTimer = null;
    this.restoreUserQuestionTitle?.();
    if (!preserveInteraction) {
      // 只有真正需要人工决定的审批才自动展开；AI 可自动审核完成的场景一律不弹窗。
      this.approvalPanelCollapsed = !this.pendingToolApprovals.some(needsHumanDecision);
      this.userQuestionActiveIndex = 0;
      this.userQuestionMinimized = false;
      this.planApprovalMinimized = false;
    }
    if (
      preserveInteraction &&
      this.pendingToolApprovals.some(
        (approval) => !previousApprovalIds.has(approval.approval_id) && needsHumanDecision(approval)
      )
    )
      this.approvalPanelCollapsed = false;
    if (!this.pendingToolApprovals.length && (!preserveInteraction || previousApprovalIds.size)) {
      this.approvalPanelCollapsed = true;
    }
    this.userQuestionDialogVisible = this.pendingUserQuestions.length > 0;
    this.taskInProgress = !!running.is_truly_active;
    this.streamingMessage = !!state.streaming && !!running.is_main_running;
    this.waitingForSubAgent = !!running.has_running_sub_agents;
    this.waitingForBackgroundCommand = !!running.has_running_background_commands;
    this.apiRequestPending = !!state.api_request_pending;
    this.goalProgress = state.goal_progress || null;
    this.goalRunning = ['running', 'reviewing', 'retrying'].includes(this.goalProgress?.status);
    this._summaryToolBatchId = state.summary_tool_batch_id || '';
    this._summaryToolBatchSequence = state.summary_tool_batch_sequence || 0;
    for (const message of display.messages || []) {
      if (message.role !== 'assistant') continue;
      for (const action of message.actions || []) {
        if (action.type === 'thinking') {
          action.collapsed = true;
          if (action.streaming) this.chatSetThinkingLock?.(action.blockId || action.id, true);
        }
        if (action.type === 'tool' && action.tool) {
          action.tool.argumentSnapshot = this.cloneToolArguments(action.tool.arguments || {});
          action.tool.argumentLabel = this.buildToolLabel(action.tool.argumentSnapshot);
          for (const alias of [
            action.id,
            action.tool.id,
            action.tool.executionId,
            action.tool.execution_id,
            action.tool.preparingId,
            action.tool.preparing_id,
            action.tool.tool_call_id
          ]) {
            if (alias != null && alias !== '') this.toolRegisterAction(action, String(alias));
          }
          const status = String(action.tool.status || '').toLowerCase();
          if (running.is_main_running && status === 'preparing') {
            for (const alias of [
              action.tool.preparingId,
              action.tool.preparing_id,
              action.tool.id
            ]) {
              if (alias != null && alias !== '') this.preparingTools.set(String(alias), action);
            }
          }
          if (
            running.is_main_running &&
            ['preparing', 'running', 'pending', 'queued', 'awaiting_user_answer'].includes(status)
          ) {
            this.toolTrackAction(action.tool.name, action);
          }
        }
      }
    }
  },
  async fetchConversationWorkflow(conversationId, session) {
    try {
      const response = await fetch(
        `/api/workflow/status?conversation_id=${encodeURIComponent(conversationId)}&workspace_id=${encodeURIComponent(session.workspaceId || '')}`,
        {
          signal: session.controller.signal
        }
      );
      const data = await responseJson(response);
      if (response.ok && ownsConversationSession(this, session)) {
        useWorkflowStore().setWorkflow(data?.snapshot, false);
      }
    } catch (error) {
      if (ownsConversationSession(this, session) && error?.name !== 'AbortError') {
        debugLog('conversation workflow unavailable', String(error));
      }
    }
  }
};
