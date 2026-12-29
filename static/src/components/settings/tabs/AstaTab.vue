<script setup lang="ts">
import UiNotice from '@/components/ui/UiNotice.vue';
import UiErrorIndicator from '@/components/ui/UiErrorIndicator.vue';
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { astaPokeSettingsKey, astaResetKey, useAstaStore, type AstaSettings } from '@/stores/asta';
import { usePersonalizationStore } from '@/stores/personalization';
import UiModelSelect from '@/components/ui/UiModelSelect.vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';
import AstaActor from '@/components/asta/AstaActor.vue';
import AstaAppearanceEditor from '@/components/asta/AstaAppearanceEditor.vue';
import AstaResetDialog from '@/components/asta/AstaResetDialog.vue';
import { t } from '@/locales';
import { isDesktopShell } from '@/utils/desktopPlatform';
const asta = useAstaStore();
const personal = usePersonalizationStore();
const settings = computed(() => asta.snapshot?.settings);
const models = ref<Array<{ key: string; label: string }>>([]);
const editing = ref(false);
const resetting = ref(false);
const idle = ref(150000);
const hard = ref(400000);
const validation = ref('');
const tiers = ['low', 'medium', 'high'] as const;
type PermissionStatus = 'authorized' | 'denied' | 'notDetermined' | 'unknown' | 'unsupported';
type Permission = { status: PermissionStatus; canOpenSettings: boolean };
const permissionBridge = (
  window as Window & {
    astrionNotificationPermissions?: { get(): Promise<Permission>; openSettings(): Promise<void> };
  }
).astrionNotificationPermissions;
const desktop = isDesktopShell();
const permission = ref<Permission | null>(
  permissionBridge ? null : { status: 'unsupported', canOpenSettings: false }
);
const permissionError = ref('');
const openingPermissionSettings = ref(false);
let permissionRequest = 0;
let disposed = false;

async function refreshPermission() {
  if (!permissionBridge || document.hidden) return;
  const owner = ++permissionRequest;
  const result = await permissionBridge
    .get()
    .catch((): Permission => ({ status: 'unknown', canOpenSettings: false }));
  if (!disposed && owner === permissionRequest) permission.value = result;
}

async function openPermissionSettings() {
  if (!permissionBridge || openingPermissionSettings.value) return;
  openingPermissionSettings.value = true;
  permissionError.value = '';
  try {
    await permissionBridge.openSettings();
  } catch {
    permissionError.value = t('asta.notificationSettingsOpenFailed');
  } finally {
    openingPermissionSettings.value = false;
  }
}
async function toggleFreePokes() {
  if (settings.value && (await asta.configure({ free_pokes: !settings.value.free_pokes }))) {
    // Wake hidden Asta tabs without waiting for their next snapshot poll.
    localStorage.setItem(astaPokeSettingsKey, crypto.randomUUID());
  }
}
function refreshAfterReset(event: StorageEvent) {
  if (event.key === astaResetKey || event.key === astaPokeSettingsKey) void asta.load();
}
onBeforeUnmount(() => {
  disposed = true;
  window.removeEventListener('storage', refreshAfterReset);
  window.removeEventListener('focus', refreshPermission);
  document.removeEventListener('visibilitychange', refreshPermission);
});
watch(
  () => asta.snapshot?.conversation_id,
  () => {
    if (!settings.value) return;
    idle.value = settings.value.idle_compression_tokens;
    hard.value = settings.value.hard_compression_tokens;
    validation.value = '';
    editing.value = false;
  }
);
async function limits() {
  if (
    !Number.isInteger(idle.value) ||
    !Number.isInteger(hard.value) ||
    idle.value < 1 ||
    hard.value < idle.value
  ) {
    validation.value = t('asta.invalidLimits');
    return;
  }
  validation.value = '';
  await asta.configure({
    idle_compression_tokens: idle.value,
    hard_compression_tokens: hard.value
  });
}
async function importModels() {
  if (!personal.loaded) await personal.fetchPersonalization();
  if (disposed) return;
  await asta.configure({
    sub_agent_model_low: personal.form.sub_agent_model_low,
    sub_agent_model_medium: personal.form.sub_agent_model_medium,
    sub_agent_model_high: personal.form.sub_agent_model_high
  });
}
onMounted(async () => {
  window.addEventListener('storage', refreshAfterReset);
  if (permissionBridge) {
    window.addEventListener('focus', refreshPermission);
    document.addEventListener('visibilitychange', refreshPermission);
    void refreshPermission();
  }
  try {
    await asta.load();
    if (disposed) return;
    if (settings.value) {
      idle.value = settings.value.idle_compression_tokens;
      hard.value = settings.value.hard_compression_tokens;
    }
    const result = await (await fetch('/api/sub_agents/models')).json();
    if (!disposed && result.success)
      models.value = result.models.map((model: any) => ({
        key: model.key,
        label: model.name || model.key
      }));
  } catch {
    /* The store retains request errors; the shared picker can load its catalog. */
  }
});
</script>
<template>
  <section class="stg-page">
    <template v-if="settings">
      <div class="stg-card">
        <div class="stg-select-row">
          <span class="stg-row-title">{{ $t('asta.model') }}</span
          ><UiModelSelect
            :model-value="settings.model"
            :label="$t('asta.model')"
            :options="models"
            :extra-options="[{ key: '', label: $t('asta.inherit') }]"
            :disabled="asta.saving"
            align-end
            @update:model-value="(value) => asta.configure({ model: value })"
          />
        </div>
        <div class="stg-toggle-row">
          <span class="stg-row-copy"
            ><span class="stg-row-title">{{ $t('asta.notifications') }}</span
            ><span class="stg-row-desc">{{ $t('asta.notificationsDesc') }}</span></span
          ><UiSwitch
            :checked="settings.notifications"
            :disabled="asta.saving"
            :label="$t('asta.notifications')"
            @toggle="asta.configure({ notifications: !settings.notifications })"
          />
        </div>
        <div v-if="desktop" class="stg-action-row">
          <span class="stg-row-copy">
            <span class="stg-row-title">{{ $t('asta.notificationPermission') }}</span>
            <span class="stg-row-desc" role="status"
              >{{ $t(`asta.notificationPermissionStatus.${permission?.status || 'loading'}`)
              }}<UiErrorIndicator :message="permissionError"
            /></span>
          </span>
          <button
            v-if="permission?.canOpenSettings && permission.status !== 'authorized'"
            type="button"
            class="stg-secondary-button"
            :disabled="openingPermissionSettings"
            @click="openPermissionSettings"
          >
            {{ $t('asta.openNotificationSettings') }}
          </button>
        </div>
        <label class="stg-input-row"
          ><span class="stg-row-title">{{ $t('asta.idleLimit') }}</span
          ><input
            v-model.number="idle"
            class="stg-number-input"
            type="number"
            min="1"
            step="1000"
            :disabled="asta.saving"
            @blur="limits"
            @keydown.enter="limits"
        /></label>
        <label class="stg-input-row"
          ><span class="stg-row-title">{{ $t('asta.hardLimit') }}</span
          ><input
            v-model.number="hard"
            class="stg-number-input"
            type="number"
            min="1"
            step="1000"
            :disabled="asta.saving"
            @blur="limits"
            @keydown.enter="limits"
        /></label>
      </div>
      <div class="stg-section-divider">
        <span class="stg-section-divider__label">{{ $t('asta.children') }}</span>
      </div>
      <div class="stg-card">
        <div v-for="tier in tiers" :key="tier" class="stg-select-row">
          <span class="stg-row-title">{{ $t(`asta.${tier}`) }}</span>
          <UiModelSelect
            :model-value="settings[`sub_agent_model_${tier}`]"
            :label="$t(`asta.${tier}`)"
            :options="models"
            :extra-options="[{ key: '', label: $t('personalization.subAgentModelUnconfigured') }]"
            :disabled="asta.saving"
            align-end
            @update:model-value="
              (value) =>
                asta.configure({ [`sub_agent_model_${tier}`]: value } as Partial<AstaSettings>)
            "
          />
        </div>
        <div class="stg-action-row">
          <span class="stg-row-desc">{{ $t('asta.importModelsDesc') }}</span>
          <button
            type="button"
            class="stg-secondary-button"
            :disabled="asta.saving"
            @click="importModels"
          >
            {{ $t('asta.importModels') }}
          </button>
        </div>
      </div>
      <div class="stg-section-divider">
        <span class="stg-section-divider__label">{{ $t('asta.appearance') }}</span>
      </div>
      <div class="stg-card">
        <div class="stg-action-row">
          <div class="asta-settings-avatar">
            <AstaActor :appearance="settings.appearance" portrait />
            <span>{{ asta.snapshot?.name }}</span>
          </div>
          <button type="button" class="stg-secondary-button" @click="editing = true">
            {{ $t('asta.customize') }}
          </button>
        </div>
        <div class="stg-toggle-row">
          <span class="stg-row-copy">
            <span class="stg-row-title">{{ $t('asta.freePokes') }}</span>
            <span class="stg-row-desc">{{ $t('asta.freePokesDesc') }}</span>
          </span>
          <UiSwitch
            :checked="settings.free_pokes"
            :disabled="asta.saving || asta.resetBusy"
            :label="$t('asta.freePokes')"
            @toggle="toggleFreePokes"
          />
        </div>
      </div>
      <div class="stg-card">
        <div class="stg-action-row">
          <span class="stg-row-desc">{{ $t('asta.resetAstaDesc') }}</span>
          <button
            type="button"
            class="stg-secondary-button danger"
            :disabled="asta.saving || asta.resetBusy"
            @click="resetting = true"
          >
            {{ $t('asta.resetAsta') }}
          </button>
        </div>
      </div>
    </template>
    <AstaResetDialog :open="resetting" kind="full" @close="resetting = false" />
    <UiNotice :message="editing || resetting ? '' : validation || asta.error" />
    <AstaAppearanceEditor :open="editing" @close="editing = false" />
  </section>
</template>
<style scoped>
.asta-settings-avatar {
  display: flex;
  align-items: center;
  gap: 12px;
}
.asta-error {
  color: var(--state-danger);
}
.stg-number-input {
  width: 110px;
}
</style>
