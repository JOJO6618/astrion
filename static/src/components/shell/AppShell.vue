<template>
  <div
    class="app-root"
    :class="{ 'native-browser-visible': browserVisible }"
    :style="browserVisible ? { '--native-browser-width': `${browser.width}px` } : undefined"
  >
    <DetachedTopBar />
    <ToastStack />
    <ConfirmDialog />
    <slot />
    <NativeBrowserHost v-if="browserAvailable" />
    <EasterEggOverlay />
  </div>
</template>

<script setup lang="ts">
import { browserLocation } from '@/utils/browserLocation';
import { computed, onMounted } from 'vue';
import { useAstaNotifications } from '@/composables/useAstaNotifications';
import { useScheduleNotifications } from '@/composables/useScheduleNotifications';
import ConfirmDialog from '@/components/shell/ConfirmDialog.vue';
import EasterEggOverlay from '@/components/shell/EasterEggOverlay.vue';
import DetachedTopBar from '@/components/shell/DetachedTopBar.vue';
import ToastStack from '@/components/shell/ToastStack.vue';
import NativeBrowserHost from '@/components/browser/NativeBrowserHost.vue';
import { useNativeBrowserStore, nativeBrowserAvailable } from '@/stores/nativeBrowser';
import { shellBridge } from '@/stores/conversationTabs';
import { browserConversationPage } from '@/components/browser/browserScope';
useScheduleNotifications();
useAstaNotifications();
onMounted(() => {
  document.getElementById('initial-conversation-opening')?.remove();
  const ready = shellBridge()?.initialContentReady;
  if (ready) requestAnimationFrame(() => requestAnimationFrame(ready));
});
const browser = useNativeBrowserStore();
const browserAvailable = nativeBrowserAvailable();
const browserVisible = computed(
  () => browser.open && browserAvailable && browserConversationPage(browserLocation.pathname)
);
</script>

<style scoped>
.app-root.native-browser-visible {
  box-sizing: border-box;
  padding-right: min(var(--native-browser-width), calc(100vw - 360px));
}
</style>
