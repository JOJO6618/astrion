<script setup lang="ts">
import { onMounted, ref } from 'vue';
import { t } from '@/locales';
import { useUiStore } from '@/stores/ui';

const props = defineProps<{ workspaceId: string }>();
const emit = defineEmits<{ close: [] }>();
const ui = useUiStore();
const current = ref<{ enabled: boolean; path: string }>();
const busy = ref(false);
const failed = ref(false);
const endpoint = `/api/remote/workspaces/${encodeURIComponent(props.workspaceId)}/sharing`;

async function request(change: boolean) {
  if (busy.value) return;
  busy.value = true;
  failed.value = false;
  try {
    const settings = current.value;
    const options: RequestInit = { cache: 'no-store' };
    if (change && settings) {
      await window.ensureCsrfToken?.();
      options.method = 'PUT';
      options.headers = { 'Content-Type': 'application/json' };
      options.body = JSON.stringify({ path: settings.path, enabled: !settings.enabled });
    }
    const response = await fetch(endpoint, options);
    const data = await response.json();
    if (!response.ok || !data.success) throw new Error(data.error || response.statusText);
    if (change) emit('close');
    else current.value = data;
  } catch (error) {
    failed.value = true;
    current.value = undefined;
    ui.pushToast({
      message: error instanceof Error ? error.message : t('auth.networkErrorRetry'),
      type: 'error'
    });
  } finally {
    busy.value = false;
  }
}

onMounted(() => request(false));
</script>

<template>
  <button type="button" :disabled="busy" @click.stop="request(Boolean(current))">
    <span>{{
      $t(
        failed
          ? 'common.retry'
          : !current
            ? 'sidebar.loadingRemoteSharing'
            : current.enabled
              ? 'sidebar.closeRemoteWorkspace'
              : 'sidebar.shareRemoteWorkspace'
      )
    }}</span>
  </button>
</template>
