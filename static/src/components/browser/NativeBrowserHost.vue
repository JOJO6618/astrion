<template><BrowserPanel v-if="available && store.open && conversationPage" ref="panel" /></template>
<script setup lang="ts">
import { useAstaStore } from '@/stores/asta';
import { browserLocation } from '@/utils/browserLocation';
import { computed, onMounted, onBeforeUnmount, ref, watch } from 'vue';
import { useNativeBrowserStore, nativeBrowserAvailable } from '@/stores/nativeBrowser';
import { useConversationTabsStore } from '@/stores/conversationTabs';
import {
  desktopSidebarBridge,
  useDesktopBrowserPanelBridge
} from '@/components/chrome/desktopSidebarBridge';
import { browserBridge } from './types';
import { browserConversationPage, browserScopeForNavigation } from './browserScope';
import BrowserPanel from './BrowserPanel.vue';
const available = nativeBrowserAvailable();
const store = useNativeBrowserStore(),
  navigation = useConversationTabsStore();
const panel = ref<InstanceType<typeof BrowserPanel> | null>(null);
const conversationPage = computed(() => browserConversationPage(browserLocation.pathname));
const asta = useAstaStore();
const scope = computed(() =>
  browserScopeForNavigation(navigation, browserLocation.pathname, asta.snapshot)
);
watch(
  [() => store.open, () => JSON.stringify(scope.value)],
  () => {
    if (!available) return;
    if (store.open && scope.value) void store.connect(scope.value);
    else store.suspend();
  },
  // Consume a complete Pinia navigation patch rather than mixing old and new fields.
  { immediate: true, flush: 'post' }
);
const subscriptions: Array<() => void> = [];
onMounted(() => {
  const bridge = browserBridge();
  if (!bridge) return;
  if (conversationPage.value) {
    let applyingShellState = false;
    const unsubscribe = useDesktopBrowserPanelBridge((open) => {
      applyingShellState = true;
      if (open) store.open = true;
      else store.hide();
      applyingShellState = false;
    });
    if (unsubscribe) {
      subscriptions.push(
        unsubscribe,
        watch(
          () => store.open,
          (open) => {
            if (!applyingShellState) desktopSidebarBridge()?.reportBrowserPanel?.(open);
          },
          { flush: 'sync' }
        )
      );
    }
  }
  subscriptions.push(bridge.onState((snapshot) => store.apply(snapshot)));
  subscriptions.push(
    bridge.onShortcut((event) => {
      if (event.lease === store.snapshot?.lease) panel.value?.shortcut(event);
    })
  );
  subscriptions.push(
    bridge.onContextMenu((event) => {
      if (event.lease === store.snapshot?.lease) panel.value?.pageContext(event);
    })
  );
  subscriptions.push(
    bridge.onAiActivity((event) => {
      // Only the visible conversation's own model activity opens the panel.
      if (
        scope.value &&
        scope.value.workspace === event.workspace &&
        scope.value.conversation === event.conversation
      )
        store.open = true;
    })
  );
  subscriptions.push(
    bridge.onMessage((event) => {
      if (event.lease === store.snapshot?.lease) store.showError(event.message || '');
    })
  );
});
onBeforeUnmount(() => {
  store.suspend();
  subscriptions.forEach((unsubscribe) => unsubscribe());
});
</script>
