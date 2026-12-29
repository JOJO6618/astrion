// @ts-nocheck
import { isViewVisible } from './viewVisibility';
import { t } from '@/locales';
import { workspaceScopedFetch as fetch } from '../workspaceRequestScope';
import { conversationViewEpoch } from '../conversation/session';
import { useGitWorktreeStore } from '@/stores/gitWorktree';

function invalidateDiff(host) {
  host._gitDiffRequestOwner = null;
  host.gitChangesLoading = false;
  host.gitChangesDiff = null;
  host.gitChangesError = '';
  host.gitChangesFoldContexts = {};
}

export const gitMethods = {
  startProjectGitSummaryIdleRefresh() {
    if (this.projectGitSummaryRefreshTimer) {
      return;
    }
    this.projectGitSummaryRefreshTimer = window.setInterval(() => {
      if (!this.isConnected || !isViewVisible()) return;
      if (typeof this.isOutputActive === 'function' && this.isOutputActive()) return;
      this.refreshProjectGitSummary?.({ idleFallback: true });
    }, 5000);
  },
  startTerminalCountIdleRefresh() {
    if (this.terminalCountRefreshTimer) return;
    this.terminalCountRefreshTimer = window.setInterval(() => {
      if (!this.isConnected || !isViewVisible()) return;
      this.fetchTerminalCount();
    }, 5000);
  },
  stopTerminalCountIdleRefresh() {
    if (!this.terminalCountRefreshTimer) return;
    window.clearInterval(this.terminalCountRefreshTimer);
    this.terminalCountRefreshTimer = null;
  },
  stopProjectGitSummaryIdleRefresh() {
    if (!this.projectGitSummaryRefreshTimer) {
      return;
    }
    window.clearInterval(this.projectGitSummaryRefreshTimer);
    this.projectGitSummaryRefreshTimer = null;
  },
  async disconnectRemoteWorkspace(bindingId) {
    const workspace = this.currentHostWorkspaceId;
    const conversation = this.currentConversationId;
    const epoch = conversationViewEpoch(this);
    if (!workspace || !conversation || this.projectGitSummary?.remote?.id !== bindingId) return;
    try {
      const response = await fetch(
        `/api/remote/workspaces/${encodeURIComponent(workspace)}/conversations/${encodeURIComponent(conversation)}/disconnect`,
        {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ binding_id: bindingId })
        }
      );
      if (!response.ok)
        throw new Error(
          t(response.status === 409 ? 'input.remoteChanged' : 'input.remoteDisconnectFailed')
        );
      if (conversationViewEpoch(this) !== epoch || this.projectGitSummary?.remote?.id !== bindingId)
        return;
      invalidateDiff(this);
      this.projectGitSummary = null;
      this.gitChangesPanelOpen = false;
      this._projectGitRequestOwner = null;
      this.projectGitSummaryRefreshing = false;
      await Promise.all([this.refreshProjectGitSummary(), this.refreshConversationSnapshot()]);
    } catch (error) {
      if (conversationViewEpoch(this) === epoch)
        this.uiPushToast({
          title: t('input.remoteDisconnect'),
          message: error.message,
          type: 'error'
        });
    }
  },
  async refreshProjectGitSummary() {
    const epoch = conversationViewEpoch(this);
    const cid = this.currentConversationId || '';
    const workspaceId = String(this.currentHostWorkspaceId || '');
    const remoteId = this.projectGitSummary?.remote?.id;
    const scope = JSON.stringify([workspaceId, cid, remoteId]);
    const worktreeStore = useGitWorktreeStore();
    const worktreeGeneration = worktreeStore.generation;
    if (
      this.projectGitSummaryRefreshing &&
      this._projectGitRequestScope === scope &&
      this._projectGitRequestGeneration === worktreeGeneration
    )
      return;
    const owner = Symbol();
    this._projectGitRequestOwner = owner;
    this._projectGitRequestScope = scope;
    this._projectGitRequestGeneration = worktreeGeneration;
    const owns = () =>
      this._projectGitRequestOwner === owner &&
      this.projectGitSummary?.remote?.id === remoteId &&
      conversationViewEpoch(this) === epoch &&
      worktreeStore.generation === worktreeGeneration;
    this.projectGitSummaryRefreshing = true;
    try {
      const query = cid ? `?conversation_id=${encodeURIComponent(cid)}` : '';
      const resp = await fetch(`/api/project/git-summary${query}`);
      const payload = await resp.json().catch(() => ({}));
      if (!owns()) return;
      if (!resp.ok || !payload?.success) {
        this.projectGitSummary = null;
        invalidateDiff(this);
        return;
      }
      const remoteUnavailable =
        payload.data?.remote && (!payload.data.has_git || payload.data.binding_error);
      if (remoteUnavailable || this.projectGitSummary?.remote?.id !== payload.data?.remote?.id) {
        invalidateDiff(this);
      }
      if (remoteUnavailable) this.gitChangesError = payload.data.binding_error || '';
      this.projectGitSummary = payload.data || null;
      if (
        cid &&
        worktreeStore.scope === `${workspaceId}:${cid}` &&
        !payload.data?.remote &&
        worktreeStore.enabled &&
        !worktreeStore.busy
      ) {
        worktreeStore.branch = payload.data?.branch || '';
        worktreeStore.directory = payload.data?.project_path || '';
        worktreeStore.active = payload.data?.git_worktree?.active === true;
      }
      if (this.gitChangesPanelOpen && !remoteUnavailable) {
        this.loadGitChangesDiff?.();
      }
    } catch (_error) {
      if (!owns()) return;
      this.projectGitSummary = null;
      invalidateDiff(this);
    } finally {
      if (this._projectGitRequestOwner === owner) this.projectGitSummaryRefreshing = false;
    }
  },
  async loadGitChangesDiff() {
    if (!this.gitChangesPanelOpen || !this.projectGitSummary) return;
    const remoteId = this.projectGitSummary.remote?.id;
    if (remoteId && (!this.projectGitSummary.has_git || this.projectGitSummary.binding_error))
      return;
    const epoch = conversationViewEpoch(this);
    const owner = Symbol();
    this._gitDiffRequestOwner = owner;
    const worktreeGeneration = useGitWorktreeStore().generation;
    const owns = () =>
      this._gitDiffRequestOwner === owner &&
      this.projectGitSummary?.remote?.id === remoteId &&
      conversationViewEpoch(this) === epoch &&
      useGitWorktreeStore().generation === worktreeGeneration;
    const retainLocalDiff =
      !remoteId && !this.gitChangesDiff?.remote && this.gitChangesDiff?.has_git;
    this.gitChangesLoading = true;
    this.gitChangesError = '';
    try {
      const context = Math.max(0, Math.min(200, Number(this.gitChangesContext || 3)));
      const foldContextMap =
        this.gitChangesFoldContexts && typeof this.gitChangesFoldContexts === 'object'
          ? this.gitChangesFoldContexts
          : {};
      const params = new URLSearchParams();
      params.set('context', String(context));
      if (this.currentConversationId) params.set('conversation_id', this.currentConversationId);
      params.set('_', String(Date.now()));
      if (Object.keys(foldContextMap).length > 0) {
        params.set('fold_context_map', JSON.stringify(foldContextMap));
      }
      const resp = await fetch(`/api/project/git-diff?${params.toString()}`, { cache: 'no-store' });
      const payload = await resp.json().catch(() => ({}));
      if (!owns()) return;
      if (!resp.ok || !payload?.success) {
        this.gitChangesError = payload?.error || t('appUi.loadGitChangesFailed');
        if (!retainLocalDiff) {
          this.gitChangesDiff = null;
        }
        return;
      }
      if (payload.data?.remote?.id !== remoteId) {
        invalidateDiff(this);
        this.gitChangesError = t('input.remoteChanged');
        return;
      }
      this.gitChangesDiff = payload.data || null;
      if (!this.gitChangesDiff?.has_git) {
        this.gitChangesPanelOpen = false;
      }
    } catch (error) {
      if (!owns()) return;
      this.gitChangesError = t('appUi.loadGitChangesFailed');
      if (!retainLocalDiff) {
        this.gitChangesDiff = null;
      }
    } finally {
      if (this._gitDiffRequestOwner === owner) this.gitChangesLoading = false;
    }
  },
  openGitChangesPanel() {
    if (!this.projectGitSummary?.has_git) return;
    if (!this.gitChangesPanelOpen) this.markRightPanelsManualOpen();
    this.gitChangesPanelOpen = !this.gitChangesPanelOpen;
    if (this.gitChangesPanelOpen) {
      this.gitChangesContext = 3;
      this.gitChangesFileContexts = {};
      this.gitChangesFoldContexts = {};
      this.loadGitChangesDiff?.();
    }
  },
  closeGitChangesPanel() {
    this.gitChangesPanelOpen = false;
  },
  expandGitChangesContext(payload) {
    const path = typeof payload === 'object' ? payload?.path : payload;
    const foldKey = typeof payload === 'object' ? payload?.foldKey : '';
    const filePath = String(path || '').trim();
    const key = String(foldKey || '').trim();
    if (!filePath || !key) return;
    const currentMap =
      this.gitChangesFoldContexts && typeof this.gitChangesFoldContexts === 'object'
        ? this.gitChangesFoldContexts
        : {};
    const fileMap =
      currentMap[filePath] && typeof currentMap[filePath] === 'object' ? currentMap[filePath] : {};
    const current = Number(fileMap[key] || 0);
    this.gitChangesFoldContexts = {
      ...currentMap,
      [filePath]: {
        ...fileMap,
        [key]: Math.min(200, (Number.isFinite(current) ? current : 0) + 20)
      }
    };
    this.loadGitChangesDiff?.();
  },
  resetGitChangesContext(path) {
    const filePath = String(path || '').trim();
    if (!filePath) return;
    const currentMap =
      this.gitChangesFoldContexts && typeof this.gitChangesFoldContexts === 'object'
        ? this.gitChangesFoldContexts
        : {};
    if (!currentMap[filePath]) {
      return;
    }
    const nextMap = { ...currentMap };
    delete nextMap[filePath];
    this.gitChangesFoldContexts = nextMap;
    this.loadGitChangesDiff?.();
  }
};
