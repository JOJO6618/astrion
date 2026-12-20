<script setup lang="ts">
import { useComputerStore } from '@/stores/computerUse';
import { useUiStore } from '@/stores/ui';
import UiErrorIndicator from '@/components/ui/UiErrorIndicator.vue';

const store = useComputerStore();
const ui = useUiStore();
</script>

<template>
  <!-- ComputerSurface owns the notification even while the menu is closed. -->
  <UiErrorIndicator
    v-if="
      store.summaryError && !ui.toastQueue.some((toast) => toast.message === store.summaryError)
    "
    silent
    :message="store.summaryError"
    :label="$t('computer.title')"
    :busy="store.refreshing"
    :retry="() => store.refresh()"
  />
</template>
