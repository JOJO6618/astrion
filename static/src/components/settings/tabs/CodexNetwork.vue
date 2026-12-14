<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';
import { t } from '@/locales';
import { useUiStore } from '@/stores/ui';

type NetworkSettings = {
  proxy_enabled: boolean;
  proxy: string | null;
  proxy_source: 'configured' | 'system' | 'env' | 'invalid' | 'none';
  effective_proxy: string | null;
};

const ui = useUiStore();
const settings = ref<NetworkSettings>();
const draft = ref('');
const busy = ref(false);
const dirty = computed(() => draft.value.trim() !== (settings.value?.proxy ?? ''));
const description = computed(() => {
  const current = settings.value;
  if (!current?.proxy_enabled) return t('personalization.codexProxyDesc');
  const address = current.effective_proxy ?? '';
  switch (current.proxy_source) {
    case 'configured':
      return t('personalization.codexProxyManual', { address });
    case 'system':
      return t('personalization.codexProxySystem', { address });
    case 'env':
      return t('personalization.codexProxyEnv', { address });
    case 'invalid':
      return t('personalization.codexProxyInvalid');
    default:
      return t('personalization.codexProxyNone');
  }
});

async function request(patch?: Partial<Pick<NetworkSettings, 'proxy_enabled' | 'proxy'>>) {
  if (busy.value) return;
  busy.value = true;
  try {
    const response = await fetch(
      '/api/codex/settings',
      patch
        ? {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify(patch)
          }
        : { cache: 'no-store' }
    );
    const data = await response.json();
    if (!response.ok || !data.success || typeof data.proxy_enabled !== 'boolean') {
      throw new Error(data.error);
    }
    settings.value = data;
    draft.value = data.proxy ?? '';
  } catch (error) {
    ui.pushToast({
      type: 'error',
      message:
        error instanceof Error && error.message === 'proxy_invalid'
          ? t('personalization.codexProxyInvalid')
          : t('personalization.codexProxyFailed')
    });
  } finally {
    busy.value = false;
  }
}

function saveAddress() {
  if (dirty.value && settings.value?.proxy_enabled) void request({ proxy: draft.value.trim() });
}

onMounted(() => void request());
</script>

<template>
  <div class="stg-section-divider">
    <span class="stg-section-divider__label">{{ $t('personalization.codexProxyTitle') }}</span>
  </div>
  <div class="stg-card">
    <div class="stg-select-row">
      <span class="stg-row-copy">
        <span class="stg-row-title">{{ $t('personalization.codexProxyEnabled') }}</span>
        <span class="stg-row-desc">{{ description }}</span>
      </span>
      <button
        v-if="!settings && !busy"
        type="button"
        class="stg-field-action is-text"
        @click="request()"
      >
        {{ $t('common.retry') }}
      </button>
      <UiSwitch
        v-else
        :label="$t('personalization.codexProxyEnabled')"
        :checked="!!settings?.proxy_enabled"
        :disabled="busy || !settings"
        @toggle="request({ proxy_enabled: !settings?.proxy_enabled })"
      />
    </div>
    <div v-if="settings?.proxy_enabled" class="stg-textarea-row">
      <span class="stg-row-copy">
        <span class="stg-row-title">{{ $t('personalization.codexProxyRowTitle') }}</span>
        <span class="stg-row-desc">{{ $t('personalization.codexProxyAddressDesc') }}</span>
      </span>
      <div class="stg-field">
        <input
          v-model="draft"
          type="text"
          :disabled="busy"
          spellcheck="false"
          autocomplete="off"
          :placeholder="$t('personalization.codexProxyPlaceholder')"
          :aria-label="$t('personalization.codexProxyRowTitle')"
          @keydown.enter.prevent="saveAddress"
        />
        <button
          v-if="dirty"
          type="button"
          class="stg-field-action is-text"
          :disabled="busy"
          @click="saveAddress"
        >
          {{ $t('common.save') }}
        </button>
      </div>
    </div>
  </div>
</template>
