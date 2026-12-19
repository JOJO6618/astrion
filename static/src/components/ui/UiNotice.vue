<script setup lang="ts">
// Renderless bridge for existing reactive form/operation messages. A failed
// poll may update the detail repeatedly without creating more notifications.
import { onBeforeUnmount, watch } from 'vue';
import { useUiStore } from '@/stores/ui';

const props = defineProps<{
  message?: string | null;
  type?: 'error' | 'success' | 'warning' | 'info';
}>();
const ui = useUiStore();
let ticket = 0;
function endProgress() {
  if (ticket && props.type === 'info') ui.dismissToast(ticket);
}
onBeforeUnmount(endProgress);
watch(
  () => props.message,
  (message) => {
    if (!message) {
      endProgress();
      ticket = 0;
      return;
    }
    if (ticket && ui.toastQueue.some((item) => item.id === ticket)) {
      ui.updateToast(ticket, { message });
    } else if (!ui.toastQueue.some((item) => item.message === message)) {
      ticket = ui.pushToast({
        message,
        type: props.type || 'error',
        duration: props.type === 'info' ? null : 4000
      });
    }
  },
  { immediate: true }
);
</script>
<template><slot /></template>
