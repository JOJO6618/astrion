import type { ConversationTab } from '@/stores/conversationTabs';
import type { BrowserScope } from './types';

interface BrowserNavigationState {
  hydrated: boolean;
  /** 本视图已 attach 且持有标签写权。 */
  ownsView: boolean;
  viewTab: ConversationTab | null;
}

export function browserConversationPage(pathname: string) {
  return !/^\/(?:settings|git|schedules|workflows?|workflow-demo)(?:\/|$)/.test(pathname);
}

/** 桌面多视图：浏览器作用域 = 本视图固定绑定的对话/空白标签（独立页面标签无浏览器）。 */
export function browserScopeForNavigation(
  state: BrowserNavigationState,
  pathname: string,
  assistant?: { workspace_id: string; conversation_id: string } | null
): BrowserScope | null {
  const tab = state.viewTab;
  if (!state.hydrated || !state.ownsView || !browserConversationPage(pathname)) return null;
  if (!tab) return null;
  if (tab.kind === 'page') {
    if (tab.pageType !== 'asta') return null;
    if (tab.browserScope)
      return {
        mode: tab.browserScope.mode,
        workspace: tab.browserScope.workspace,
        conversation: tab.browserScope.conversation
      };
    if (!assistant?.conversation_id) return null;
    return {
      mode: 'agent',
      workspace: assistant.workspace_id,
      conversation: assistant.conversation_id
    };
  }
  // The conversation id owns browser tabs so the model's tabs follow the conversation;
  // /new tabs use the stable key until the first message creates the conversation.
  return {
    mode: tab.conversationKind,
    workspace: tab.workspaceId,
    conversation: tab.conversationId || tab.key,
    key: tab.key
  };
}
