// @ts-nocheck
import { beginAuxiliaryRequest, invalidateAuxiliaryRequest } from './auxiliaryOwnership';
import { t } from '@/locales';
import { workspaceScopedFetch as fetch } from './workspaceRequestScope';

export type VersioningActor = { id: string; name: string };
export type VersioningRestoreResult = {
  message: string;
  error: boolean;
  files: { path: string; status: string; reason?: string | null; root?: string }[];
  reportPath: string;
  copy?: { conversationId: string; sourceId: string; workspaceId: string };
};

const versioningUrl = (conversationId: string) =>
  `/api/conversations/${encodeURIComponent(conversationId)}/versioning`;
const actorQuery = (actorId: string) => `?actor_id=${encodeURIComponent(actorId)}`;

function clearSelection(host) {
  invalidateAuxiliaryRequest(host, 'version-detail');
  host.versioningSelectedSeq = null;
  host.versioningSelectedDetail = null;
  host.versioningDetailLoading = false;
}

export const versioningMethods = {
  async fetchVersioningStatus(
    conversationId = this.currentConversationId,
    { silent = false } = {}
  ) {
    if (!conversationId || conversationId !== this.currentConversationId) return null;
    const owns = beginAuxiliaryRequest(this, 'version-status');
    try {
      const resp = await fetch(versioningUrl(conversationId));
      const data = await resp.json().catch(() => ({}));
      if (!owns()) return null;
      if (!resp.ok || !data?.success) {
        throw new Error(data?.error || t('appMessages.versioningFetchStatusFailed'));
      }
      const payload = data.data || {};
      this.versioningEnabled = !!payload.enabled;
      this.versioningRestoreAvailable = payload.restore_available === true;
      this.versioningActors = Array.isArray(payload.actors) ? payload.actors : [];
      if (
        this.versioningActorId &&
        !this.versioningActors.some((actor) => actor.id === this.versioningActorId)
      ) {
        this.versioningActorId = '';
        invalidateAuxiliaryRequest(this, 'version-list');
        this.versioningListLoading = false;
        this.versioningCheckpoints = [];
        clearSelection(this);
      }
      return payload;
    } catch (error) {
      if (!owns()) return null;
      this.versioningRestoreAvailable = null;
      if (!silent) {
        this.uiPushToast({
          title: t('common.versioning'),
          message: error?.message || t('appMessages.versioningFetchStatusFailed'),
          type: 'error'
        });
      }
      return null;
    }
  },

  async fetchVersioningCheckpoints() {
    const conversationId = this.currentConversationId;
    const actorId = this.versioningActorId;
    if (!conversationId || !actorId) return;
    const owns = beginAuxiliaryRequest(this, 'version-list');
    this.versioningCheckpoints = [];
    clearSelection(this);
    this.versioningListLoading = true;
    try {
      const resp = await fetch(
        `${versioningUrl(conversationId)}/checkpoints${actorQuery(actorId)}`
      );
      const data = await resp.json().catch(() => ({}));
      if (!owns() || this.versioningActorId !== actorId) return;
      if (!resp.ok || !data?.success) {
        throw new Error(data?.error || t('appMessages.versioningLoadCheckpointsFailed'));
      }
      this.versioningCheckpoints = Array.isArray(data?.data?.items) ? data.data.items : [];
    } catch (error) {
      if (!owns() || this.versioningActorId !== actorId) return;
      this.uiPushToast({
        title: t('common.versioning'),
        message: error?.message || t('appMessages.versioningLoadCheckpointsFailed'),
        type: 'error'
      });
    } finally {
      if (owns()) this.versioningListLoading = false;
    }
  },

  openVersioningDialog() {
    this.versioningDialogOpen = true;
    this.versioningRestoreMode = 'overwrite';
    this.versioningTrackingMode = 'conversation_only';
    this.versioningActorId = 'main';
    this.versioningActors = [{ id: 'main', name: 'main' }];
    this.versioningCheckpoints = [];
    this.versioningRestoreAvailable = null;
    this.versioningRestoreResult = null;
    clearSelection(this);
    return this.refreshVersioningDialog();
  },

  closeVersioningDialog() {
    this.versioningDialogOpen = false;
    invalidateAuxiliaryRequest(this, 'version-dialog');
    invalidateAuxiliaryRequest(this, 'version-list');
    invalidateAuxiliaryRequest(this, 'version-restore');
    this.versioningLoading = false;
    this.versioningListLoading = false;
    this.versioningRestoring = false;
    clearSelection(this);
  },

  async refreshVersioningDialog() {
    const conversationId = this.currentConversationId;
    if (!conversationId) return;
    const owns = beginAuxiliaryRequest(this, 'version-dialog');
    this.versioningLoading = true;
    try {
      const status = await this.fetchVersioningStatus(conversationId);
      if (!owns() || !this.versioningDialogOpen || !status) return;
      const actorId = this.versioningActorId;
      const selectedSeq = this.versioningSelectedSeq;
      await this.fetchVersioningCheckpoints();
      if (owns() && actorId === this.versioningActorId && selectedSeq != null) {
        await this.selectVersioningCheckpoint(selectedSeq);
      }
    } finally {
      if (owns()) this.versioningLoading = false;
    }
  },

  selectVersioningActor(actorId: string) {
    if (this.versioningRestoring || actorId === this.versioningActorId) return;
    if (!this.versioningActors.some((actor) => actor.id === actorId)) return;
    this.versioningActorId = actorId;
    return this.fetchVersioningCheckpoints();
  },

  async toggleConversationVersioning(enabled: boolean) {
    const conversationId = this.currentConversationId;
    if (!conversationId) {
      this.versioningEnabled = enabled;
      this.uiPushToast({
        title: t('common.versioning'),
        message: enabled
          ? t('appMessages.versioningEnabledForNext')
          : t('appMessages.versioningDisabledForNext'),
        type: 'success'
      });
      return;
    }
    const owns = beginAuxiliaryRequest(this, 'version-dialog');
    this.versioningLoading = true;
    try {
      const resp = await fetch(versioningUrl(conversationId), {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ enabled, mode: 'overwrite' })
      });
      const data = await resp.json().catch(() => ({}));
      if (!owns()) return;
      if (!resp.ok || !data?.success) {
        throw new Error(data?.error || t('appMessages.versioningToggleFailed'));
      }
      this.versioningEnabled = !!data?.data?.enabled;
      this.uiPushToast({
        title: t('common.versioning'),
        message: this.versioningEnabled
          ? t('appMessages.versioningOn')
          : t('appMessages.versioningOff'),
        type: 'success'
      });
      await this.refreshVersioningDialog();
    } catch (error) {
      if (!owns()) return;
      this.uiPushToast({
        title: t('common.versioning'),
        message: error?.message || t('appMessages.versioningSwitchFailed'),
        type: 'error'
      });
    } finally {
      if (owns()) this.versioningLoading = false;
    }
  },

  async selectVersioningCheckpoint(value: number | string) {
    const seq = Number(value);
    const conversationId = this.currentConversationId;
    const actorId = this.versioningActorId;
    if (!conversationId || !actorId || this.versioningRestoring) return;
    if (
      !Number.isSafeInteger(seq) ||
      !this.versioningCheckpoints.some((item) => Number(item.seq) === seq)
    )
      return;
    const owns = beginAuxiliaryRequest(this, 'version-detail');
    this.versioningSelectedSeq = seq;
    this.versioningSelectedDetail = null;
    this.versioningDetailLoading = true;
    try {
      const resp = await fetch(
        `${versioningUrl(conversationId)}/checkpoints/${seq}${actorQuery(actorId)}`
      );
      const data = await resp.json().catch(() => ({}));
      if (!owns()) return;
      if (!resp.ok || !data?.success) {
        throw new Error(data?.error || t('appMessages.versioningLoadDetailFailed'));
      }
      this.versioningSelectedDetail = data.data || null;
    } catch (error) {
      if (!owns()) return;
      this.uiPushToast({
        title: t('common.versioning'),
        message: error?.message || t('appMessages.versioningLoadDetailFailed'),
        type: 'error'
      });
    } finally {
      if (owns()) this.versioningDetailLoading = false;
    }
  },

  async confirmVersioningRestore() {
    const conversationId = this.currentConversationId;
    const workspaceId = this.currentHostWorkspaceId;
    const seq = this.versioningSelectedSeq;
    const actor = this.versioningActors.find((item) => item.id === this.versioningActorId);
    if (
      !conversationId ||
      !actor ||
      seq == null ||
      !this.versioningDialogOpen ||
      !this.versioningSelectedDetail
    )
      return;
    if (
      !this.versioningEnabled ||
      !this.versioningRestoreAvailable ||
      this.versioningLoading ||
      this.versioningRestoring
    )
      return;

    const owns = beginAuxiliaryRequest(this, 'version-restore');
    const restoreMode = actor.id === 'main' ? this.versioningRestoreMode : 'overwrite';
    const trackingMode = this.versioningTrackingMode;
    const checkpoint = this.versioningCheckpoints.find((item) => Number(item.seq) === seq);
    const before =
      checkpoint?.boundary === 'before' || this.versioningSelectedDetail.boundary === 'before';
    const modeKey =
      actor.id !== 'main'
        ? 'appMessages.versioningRestoreActorOverwrite'
        : restoreMode === 'copy'
          ? 'appMessages.versioningModeCopy'
          : 'appMessages.versioningModeOverwrite';
    this.versioningRestoring = true;
    try {
      const confirmed = await this.confirmAction({
        title: t('appMessages.versioningRestoreConfirmTitle'),
        message: t(
          before
            ? 'appMessages.versioningRestoreBeforeConfirmMessage'
            : 'appMessages.versioningRestoreConfirmMessage',
          {
            actor: actor.id === 'main' ? t('overlay.versioningMainActor') : actor.name || actor.id,
            scope: t(
              trackingMode === 'conversation_only'
                ? 'appMessages.versioningScopeConversationOnly'
                : 'appMessages.versioningScopeConversationAndWorkspace'
            ),
            mode: t(modeKey),
            seq
          }
        ),
        confirmText: t('appMessages.versioningRestoreConfirmText'),
        cancelText: t('common.cancel')
      });
      if (!confirmed || !owns() || !this.versioningDialogOpen || !this.versioningRestoreAvailable)
        return;
      const resp = await fetch(`${versioningUrl(conversationId)}/restore`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          seq,
          actor_id: actor.id,
          mode: restoreMode,
          tracking_mode: trackingMode
        })
      });
      const data = await resp.json().catch(() => ({}));
      if (!owns()) return;
      const success = resp.ok && data?.success === true;
      const result = success ? data.data : data;
      const copy =
        success && restoreMode === 'copy' && result?.conversation_id
          ? { conversationId: result.conversation_id, sourceId: conversationId, workspaceId }
          : undefined;
      this.versioningRestoreResult = {
        error: !success,
        message: success
          ? t(copy ? 'appMessages.versioningRestoreCopyDone' : 'appMessages.versioningRestoreDone')
          : data?.error || t('appMessages.versioningRestoreFailed'),
        files: Array.isArray(result?.files) ? result.files : [],
        reportPath: typeof result?.report_path === 'string' ? result.report_path : '',
        copy
      };
      if (!success) {
        await this.fetchVersioningStatus(conversationId, { silent: true });
        return;
      }
      this.closeVersioningDialog();
      if (!copy) {
        void this.refreshConversationSnapshot();
        void this.subAgentFetch();
        void this.loadConversationsList({ background: true, autoEnter: false });
      }
    } catch (error) {
      if (owns()) {
        this.uiPushToast({
          title: t('common.versioning'),
          message: error?.message || t('appMessages.versioningRestoreFailed'),
          type: 'error'
        });
      }
    } finally {
      if (owns()) this.versioningRestoring = false;
    }
  },

  closeVersioningRestoreResult() {
    const copy = this.versioningRestoreResult?.copy;
    this.versioningRestoreResult = null;
    if (
      copy &&
      copy.sourceId === this.currentConversationId &&
      copy.workspaceId === this.currentHostWorkspaceId
    ) {
      void this.handleSelectWorkspaceConversation(copy, { force: true });
    }
  }
};
