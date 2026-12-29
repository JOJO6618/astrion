<script setup lang="ts">
import UiNotice from '@/components/ui/UiNotice.vue';
import UiErrorIndicator from '@/components/ui/UiErrorIndicator.vue';
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import UiDialog from '@/components/ui/UiDialog.vue';
import UiDialogButton from '@/components/ui/UiDialogButton.vue';
import UiModelSelect from '@/components/ui/UiModelSelect.vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';
import { useDreamStore } from '@/stores/dream';
import { t, currentLocale } from '@/locales';

const dream = useDreamStore();
const firstUse = ref(false);
const days = ref(7);
const time = ref('');
const timeEditing = ref(false);
const validation = ref('');
const models = ref<Array<{ key: string; label: string }>>([]);
const settings = computed(() => dream.snapshot?.settings);
const progress = computed(() => dream.snapshot?.progress);
const defaultGroup = computed(() => {
  void currentLocale.value;
  return [{ key: '', label: t('dream.inheritLow') }];
});
const defaultSummary = computed(() => {
  void currentLocale.value;
  return [{ key: '', label: t('dream.inheritHigh') }];
});
let timer: ReturnType<typeof setInterval> | undefined;
let disposed = false;

async function refresh() {
  await dream.load();
  if (!timeEditing.value && settings.value) time.value = settings.value.nightly_time;
}

async function toggle() {
  if (!settings.value) return;
  if (!settings.value.enabled && !settings.value.initialized) {
    days.value = 7;
    firstUse.value = true;
    return;
  }
  await dream.configure({ enabled: !settings.value.enabled });
}

async function enable(lookback: number) {
  if (!Number.isInteger(lookback) || lookback < 0 || lookback > 36500) {
    validation.value = t('dream.invalidDays');
    return;
  }
  validation.value = '';
  if (await dream.configure({ enabled: true, initial_lookback_days: lookback }))
    firstUse.value = false;
}

async function saveTime() {
  if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(time.value)) {
    validation.value = t('dream.invalidTime');
    return;
  }
  validation.value = '';
  if (
    time.value === settings.value?.nightly_time ||
    (await dream.configure({ nightly_time: time.value }))
  ) {
    timeEditing.value = false;
  }
}

async function toggleSource(id: string) {
  if (!settings.value) return;
  const excluded = new Set(settings.value.excluded_sources);
  if (excluded.has(id)) excluded.delete(id);
  else excluded.add(id);
  await dream.configure({ excluded_sources: [...excluded] });
}

onMounted(async () => {
  await refresh();
  try {
    const response = await fetch('/api/sub_agents/models');
    const value = await response.json();
    if (response.ok && value.success)
      models.value = value.models.map((model: { key: string; name: string }) => ({
        key: model.key,
        label: model.name || model.key
      }));
  } catch {
    /* The shared model picker also loads its catalog. */
  }
  if (!disposed)
    timer = setInterval(() => {
      void refresh();
    }, 3000);
});
onBeforeUnmount(() => {
  disposed = true;
  clearInterval(timer);
});
</script>

<template>
  <section class="stg-page">
    <div v-if="settings" class="stg-card">
      <div class="stg-toggle-row">
        <span class="stg-row-copy">
          <span class="stg-row-title"
            >{{ $t('dream.enabled') }}<UiErrorIndicator :message="progress?.error"
          /></span>
          <span class="stg-row-desc">{{ $t('dream.enabledDesc') }}</span>
          <span class="stg-row-desc dream-progress" aria-live="polite">
            <span>{{ $t('dream.progress', { days: progress?.completed_days || 0 }) }}</span>
            <span v-if="progress?.running">{{
              $t('dream.running', {
                completed: progress.groups_completed || 0,
                total: progress.groups_total || 0
              })
            }}</span>
            <span v-else-if="progress?.retry_batches">{{
              $t('dream.pending', { count: progress.retry_batches })
            }}</span>
          </span>
        </span>
        <UiSwitch
          :checked="settings.enabled"
          :disabled="dream.saving"
          :label="$t('dream.enabled')"
          @toggle="toggle"
        />
      </div>
      <div class="stg-input-row">
        <label class="stg-row-copy" for="dream-nightly-time">
          <span class="stg-row-title">{{ $t('dream.nightlyTime') }}</span>
          <span class="stg-row-desc">{{ $t('dream.nightlyTimeDesc') }}</span>
        </label>
        <input
          id="dream-nightly-time"
          v-model="time"
          class="dream-time stg-number-input"
          type="text"
          inputmode="numeric"
          maxlength="5"
          :disabled="dream.saving"
          @focus="timeEditing = true"
          @blur="saveTime"
          @keydown.enter="saveTime"
        />
      </div>
      <div class="stg-select-row">
        <span class="stg-row-title">{{ $t('dream.groupModel') }}</span>
        <UiModelSelect
          :label="$t('dream.groupModel')"
          :model-value="settings.group_model"
          :options="models"
          :extra-options="defaultGroup"
          :disabled="dream.saving"
          align-end
          @update:model-value="(value) => dream.configure({ group_model: value })"
        />
      </div>
      <div class="stg-select-row">
        <span class="stg-row-title">{{ $t('dream.summaryModel') }}</span>
        <UiModelSelect
          :label="$t('dream.summaryModel')"
          :model-value="settings.summary_model"
          :options="models"
          :extra-options="defaultSummary"
          :disabled="dream.saving"
          align-end
          @update:model-value="(value) => dream.configure({ summary_model: value })"
        />
      </div>
    </div>
    <template v-if="settings">
      <div class="stg-section-divider">
        <span class="stg-section-divider__label">{{ $t('dream.sources') }}</span>
      </div>
      <div class="stg-card">
        <div v-for="source in dream.snapshot?.sources" :key="source.id" class="stg-toggle-row">
          <span class="stg-row-title">{{ source.label }}</span>
          <UiSwitch
            :checked="!settings.excluded_sources.includes(source.id)"
            :disabled="dream.saving"
            :label="source.label"
            @toggle="toggleSource(source.id)"
          />
        </div>
      </div>
    </template>
    <UiNotice :message="validation || dream.error" />
    <UiDialog
      :open="firstUse"
      :title="$t('dream.firstTitle')"
      :busy="dream.saving"
      @close="firstUse = false"
    >
      <p>{{ $t('dream.firstPrompt') }}</p>
      <label class="dream-lookback" for="dream-lookback-days">
        <span>{{ $t('dream.lookback') }}</span>
        <input
          id="dream-lookback-days"
          v-model.number="days"
          class="stg-number-input"
          type="number"
          min="1"
          max="36500"
          step="1"
        />
      </label>
      <template #actions>
        <UiDialogButton :disabled="dream.saving" @click="enable(0)">{{
          $t('dream.skip')
        }}</UiDialogButton>
        <UiDialogButton
          variant="primary"
          :disabled="dream.saving || !Number.isInteger(days) || days < 1"
          @click="enable(days)"
          >{{ $t('dream.start') }}</UiDialogButton
        >
      </template>
    </UiDialog>
  </section>
</template>

<style scoped>
.dream-progress {
  display: flex;
  gap: 10px;
  white-space: nowrap;
}
.dream-progress > span {
  overflow: hidden;
  text-overflow: ellipsis;
}

.dream-time {
  width: 80px;
}
.dream-lookback {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 20px;
  margin-top: 20px;
}
</style>
