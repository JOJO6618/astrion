import { t } from '@/locales';
import { conversationTitleDeadline, firstMessageTitle } from '@/composables/useConversationTitle';
import { useConversationTabsStore } from '../../../stores/conversationTabs';
import { useConversationStore } from '../../../stores/conversation';
import { usePersonalizationStore } from '../../../stores/personalization';
import { createTaskPayload } from '../../../stores/taskPolling';
import { attachMessageTask, MessageRejectedError, postMessageTask } from './ownership';
import {
  beginConversationSubmission,
  endConversationSubmission,
  ownsConversationSession,
  type ConversationSession
} from '../conversation/session';

function submissionId() {
  if (crypto.randomUUID) return crypto.randomUUID();
  // getRandomValues also works on a Host Web page opened over LAN HTTP.
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 15) | 64;
  bytes[8] = (bytes[8] & 63) | 128;
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
  return [
    hex.slice(0, 8),
    hex.slice(8, 12),
    hex.slice(12, 16),
    hex.slice(16, 20),
    hex.slice(20)
  ].join('-');
}

export async function sendFirstMessage(
  host: any,
  session: ConversationSession,
  draft: any,
  message: string,
  images: any[],
  videos: any[],
  options: any
) {
  // A failed first send still owns this blank page. Let the user retry or
  // remove that bubble before accepting a different first message here.
  if (
    host.messages.some(
      (item: any) => item.retryDelivery && ['failed', 'unconfirmed'].includes(item.deliveryState)
    )
  ) {
    host.uiPushToast({ message: t('appMessages.firstMessageUnresolved'), type: 'info' });
    return false;
  }
  // Keep the exact payload for an uncertain response, even if the composer or
  // model settings change before the user retries.
  const body = JSON.stringify({
    ...createTaskPayload(message, images, videos, null, options),
    workspace_id: session.workspaceId,
    conversation_settings: options.conversation_settings,
    first_submission_id: submissionId()
  });
  const tab = host.captureDesktopCreationTab?.();
  const bubble = host.chatAddUserMessage(
    message,
    images,
    videos,
    [],
    'user',
    options.files.length ? { files: options.files } : {}
  );
  host.blankHeroActive = false;
  host.blankHeroExiting = false;
  if (draft) host.completeComposerDraftSubmission(draft);
  if (host.autoScrollEnabled) host.scrollToBottom();
  let accepted: any = null;
  let attached = false;
  let bound = !tab;
  const owns = () => ownsConversationSession(host, session);
  bubble.dismissFailedDelivery = () => {
    if (!owns() || bubble.deliveryState !== 'failed' || session.submission) return;
    const index = host.messages.indexOf(bubble);
    if (index >= 0) host.messages.splice(index, 1);
  };

  const attempt = async () => {
    bubble.deliveryState = accepted ? 'syncing' : 'sending';
    let backupToast = null;
    try {
      if (!accepted) {
        const form = usePersonalizationStore().form;
        if (form.versioning_enabled_by_default && form.versioning_backup_mode === 'full') {
          backupToast = host.uiPushToast({
            title: t('appMessages.initializingBackupTitle'),
            message: t('appMessages.initializingBackupMessage'),
            type: 'info',
            duration: null,
            closable: false
          });
          host.versioningInitializingBackupToastId = backupToast;
        }
        accepted = await postMessageTask(session, body);
      }
      if (!owns()) return false;
      const id = accepted.conversation_id;
      if (!session.conversationId) {
        host.adoptComposerDraftConversation(id);
        session.conversationId = id;
        host.currentConversationId = id;
        host.conversationTitleWaitUntil = conversationTitleDeadline(
          accepted.created_at ?? Date.now()
        );
        host.currentConversationTitle = firstMessageTitle(message);
        useConversationStore().recordFirstMessage(session.workspaceId, {
          id,
          title: t('common.newConversation'),
          updated_at: new Date().toISOString(),
          total_messages: 1
        });
        if (!accepted.replayed) {
          host.scheduleGeneratedTitleRefresh?.('first-message', { conversationId: id });
        }
        const suffix = tab ? `?workspace_id=${encodeURIComponent(tab.workspaceId)}` : '';
        history.replaceState(
          { conversationId: id },
          '',
          `/${host.stripConversationPrefix(id)}${suffix}`
        );
        void host.refreshConversationListSilently?.('first-message');
      }
      delete bubble.deliveryState;
      if (!attached && !accepted.replayed) {
        host.taskInProgress = true;
        host.stopRequested = false;
        host.chatStartAssistantMessage();
        attachMessageTask(host, session, accepted, bubble, host.messages[host.currentMessageIndex]);
        attached = true;
        host.monitorShowPendingReply?.();
        // The task can already stream and be stopped while its tab is binding.
        if (session.submission) endConversationSubmission(session, session.submission);
      }
      if (!bound) {
        const result = await useConversationTabsStore().bindConversation(
          tab.key,
          tab.workspaceId,
          id,
          host.conversationTitleWaitUntil
            ? t('common.newConversation')
            : host.currentConversationTitle
        );
        if (!owns()) return false;
        if (!result?.bound) throw new Error(t('appMessages.firstMessageSyncFailed'));
        bound = true;
      }
      if (accepted.replayed) {
        const result = await host.enterConversation(id, {
          session,
          workspaceId: session.workspaceId,
          urlMode: 'none',
          source: 'navigation-recovery'
        });
        if (!owns()) return false;
        if (!result?.success)
          throw new Error(result?.error || t('appMessages.firstMessageSyncFailed'));
      }
      if (tab && !host.conversationTitleWaitUntil) {
        void useConversationTabsStore().updateTitle(
          id,
          host.currentConversationTitle,
          tab.workspaceId
        );
      }
      if (images.length) host.conversationHasImages = true;
      if (videos.length) host.conversationHasVideos = true;
      void host.refreshRunningWorkspaceTasks?.();
      delete bubble.retryDelivery;
      delete bubble.dismissFailedDelivery;
      return true;
    } catch (error) {
      if (!owns()) return false;
      bubble.deliveryState = accepted
        ? 'sync-failed'
        : error instanceof MessageRejectedError
          ? 'failed'
          : 'unconfirmed';
      host.uiPushToast({
        title: t(
          accepted
            ? 'appMessages.firstMessageSyncFailed'
            : bubble.deliveryState === 'unconfirmed'
              ? 'appMessages.firstMessageUnconfirmed'
              : 'appMessages.sendFailedTitle'
        ),
        message: error instanceof Error ? error.message : String(error),
        type: 'error'
      });
      return !!accepted;
    } finally {
      if (backupToast != null) {
        host.uiDismissToast(backupToast);
        if (host.versioningInitializingBackupToastId === backupToast)
          host.versioningInitializingBackupToastId = null;
      }
    }
  };

  bubble.retryDelivery = async () => {
    if (!owns()) return;
    const submission = beginConversationSubmission(session);
    if (!submission) return;
    try {
      await attempt();
    } finally {
      endConversationSubmission(session, submission);
      if (owns() && session.conversationId) host.startRunningStateReconcile?.();
    }
  };
  return attempt();
}
