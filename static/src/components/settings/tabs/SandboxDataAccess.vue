<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { onViewVisibilityChange } from '@/app/methods/ui/viewVisibility';
import UiErrorIndicator from '@/components/ui/UiErrorIndicator.vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';

interface AccessState {
  saved: boolean;
  effective: boolean;
}

const state = ref<AccessState>();
const saving = ref(false);
const loading = ref(false);
const failure = ref<{ next?: boolean; detail: string }>();
let revision = 0;
let unsubscribe: (() => void) | undefined;

async function request(next?: boolean) {
  if (saving.value) return;
  const owner = ++revision;
  saving.value = next !== undefined;
  loading.value = true;
  try {
    const response = await fetch('/api/sandbox/data-access', {
      cache: 'no-store',
      ...(next === undefined
        ? {}
        : {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ allowed: next })
          })
    });
    const result = await response.json();
    if (owner !== revision) return;
    if (
      !response.ok ||
      result?.success !== true ||
      typeof result.saved !== 'boolean' ||
      typeof result.effective !== 'boolean' ||
      (next !== undefined && result.saved !== next)
    ) {
      failure.value = { next, detail: typeof result?.error === 'string' ? result.error : '' };
      return;
    }
    state.value = result;
    // Refreshing the stored value cannot confirm a failed write unless it matches.
    if (
      next !== undefined ||
      failure.value?.next === undefined ||
      failure.value.next === result.saved
    )
      failure.value = undefined;
  } catch (error) {
    if (owner === revision) failure.value = { next, detail: String(error) };
  } finally {
    if (owner === revision) {
      loading.value = false;
      saving.value = false;
    }
  }
}

function refresh() {
  if (!document.hidden) void request();
}

onMounted(() => {
  void request();
  unsubscribe = onViewVisibilityChange((visible) => {
    if (visible) refresh();
  });
  document.addEventListener('visibilitychange', refresh);
});
onBeforeUnmount(() => {
  revision++;
  unsubscribe?.();
  document.removeEventListener('visibilitychange', refresh);
});
</script>

<template>
  <div class="stg-toggle-row">
    <span class="stg-row-copy">
      <span class="stg-row-title data-access-title">
        <span :title="$t('sandbox.dataAccess')">{{ $t('sandbox.dataAccess') }}</span>
        <UiErrorIndicator
          :label="$t('sandbox.dataAccess')"
          :message="failure ? failure.detail || $t('sandbox.dataAccessFailed') : ''"
          :busy="loading"
          :retry="() => request(failure?.next)"
        />
        <span
          v-if="state && state.effective !== state.saved"
          class="data-access-restart"
          role="status"
          :title="$t('sandbox.dataRestart')"
          >{{ $t('sandbox.dataRestart') }}</span
        >
      </span>
      <span class="stg-row-desc">{{ $t('sandbox.dataAccessDesc') }}</span>
    </span>
    <UiSwitch
      v-if="state"
      :checked="state.saved"
      :disabled="saving"
      :label="$t('sandbox.dataAccess')"
      @toggle="request(!state.saved)"
    />
  </div>
</template>

<style scoped>
.data-access-title {
  display: flex;
  align-items: center;
  height: 20px;
}
.data-access-title > span {
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.data-access-restart {
  flex: none;
  max-width: 55%;
  margin-inline-start: 8px;
  font-weight: 400;
  font-size: 12px;
  color: var(--state-warning);
}
</style>
