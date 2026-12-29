import { computed, shallowReactive, watch } from 'vue';
import { usePersonalizationStore } from '@/stores/personalization';
import { workspaceScopedFetch } from '@/app/methods/workspaceRequestScope';

export interface PinnedConversation {
  workspace_id: string;
  conversation_id: string;
}

export const pinnedConversationKey = (workspaceId: string, conversationId: string) =>
  JSON.stringify([workspaceId, conversationId]);

export function usePinnedConversations(
  chatMode: () => boolean,
  findTitle: (pin: PinnedConversation) => string | undefined
) {
  const preferences = usePersonalizationStore();
  const titles = shallowReactive(new Map<string, string>());
  const pins = computed(() => preferences.form.sidebar_pinned_conversations);
  const pinnedKeys = computed(
    () =>
      new Set(pins.value.map((pin) => pinnedConversationKey(pin.workspace_id, pin.conversation_id)))
  );
  const modePins = computed(() => pins.value.filter((pin) => chatMode() === !pin.workspace_id));
  const isPinned = (workspaceId: string, conversationId: string) =>
    pinnedKeys.value.has(pinnedConversationKey(workspaceId, conversationId));

  watch(
    modePins,
    (current, _, onCleanup) => {
      const request = new AbortController();
      onCleanup(() => request.abort());
      for (const pin of current) {
        const key = pinnedConversationKey(pin.workspace_id, pin.conversation_id);
        const title = findTitle(pin);
        if (title) titles.set(key, title);
        if (titles.has(key)) continue;
        const id = encodeURIComponent(pin.conversation_id);
        const url = pin.workspace_id
          ? `/api/conversations/${id}?workspace_id=${encodeURIComponent(pin.workspace_id)}`
          : `/api/chat/conversations/${id}`;
        void workspaceScopedFetch(url, { signal: request.signal })
          .then(async (response) => {
            if (!response.ok) return;
            const result = await response.json();
            const title = pin.workspace_id ? result.data?.title : result.data?.document?.title;
            if (!request.signal.aborted && typeof title === 'string') titles.set(key, title);
          })
          .catch(() => {});
      }
    },
    { immediate: true }
  );

  const pinnedRows = computed(() =>
    modePins.value.flatMap((pin) => {
      const key = pinnedConversationKey(pin.workspace_id, pin.conversation_id);
      const title = findTitle(pin) || titles.get(key);
      return title === undefined ? [] : [{ ...pin, key, title }];
    })
  );

  function togglePin(workspaceId: string, conversationId: string, title?: string) {
    const pin = { workspace_id: workspaceId, conversation_id: conversationId };
    const key = pinnedConversationKey(workspaceId, conversationId);
    const next = isPinned(workspaceId, conversationId)
      ? pins.value.filter(
          (item) => pinnedConversationKey(item.workspace_id, item.conversation_id) !== key
        )
      : [pin, ...pins.value].slice(0, 100);
    if (title) titles.set(key, title);
    preferences.updateField({ key: 'sidebar_pinned_conversations', value: next });
    return preferences.flushAutoSave();
  }

  return { pinnedRows, isPinned, togglePin };
}
