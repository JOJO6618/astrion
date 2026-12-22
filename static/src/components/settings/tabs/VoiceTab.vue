<script setup lang="ts">
import UiErrorIndicator from '@/components/ui/UiErrorIndicator.vue';
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import UiSelect from '@/components/ui/UiSelect.vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';
import { onViewVisibilityChange } from '@/app/methods/ui/viewVisibility';
import { createSaveQueue } from '@/utils/saveQueue';
import { currentLocale, t } from '@/locales';
import {
  shortcutFor,
  shortcutLabel,
  type SpeechInfo,
  type SpeechPreferences
} from '@/composables/speechBridge';

const bridge = window.astrionSpeech;
const info = ref<SpeechInfo>();
const prefs = computed(() => info.value?.preferences);
const requesting = ref(false);
let disposed = false;
const saving = ref(false),
  capturing = ref(false),
  error = ref('');
let revision = 0,
  modifier = '';
let unsubscribe: (() => void) | undefined;
const languages = computed(() => {
  const data = info.value;
  if (!data) return [];
  const names = new Intl.DisplayNames(currentLocale.value, { type: 'language' });
  const label = (tag: string) => {
    try {
      return names.of(tag) || tag;
    } catch {
      return tag;
    }
  };
  const choices = data.languages.map((value) => ({ value, label: label(value) }));
  choices.sort((a, b) => a.label.localeCompare(b.label, currentLocale.value));
  return [
    { value: 'system', label: t('speech.followSystem', { language: label(data.system) }) },
    ...choices
  ];
});
const permissions = computed(() =>
  (['speech', 'microphone'] as const).map((key) => {
    const status = info.value?.[key];
    const denied = status === (key === 'speech' ? 1 : 2);
    const state =
      status === 3 ? 'allowed' : status === 0 ? 'unknown' : denied ? 'denied' : 'restricted';
    return {
      key,
      action: status === 0 && info.value?.declared ? 'authorize' : denied ? 'openPrivacy' : null,
      label: t(key === 'speech' ? 'speech.recognition' : 'speech.microphone'),
      state: t(`speech.${state}`)
    };
  })
);
let pending: Partial<SpeechPreferences> = {};
const saves = createSaveQueue({
  async run() {
    const patch = pending;
    pending = {};
    await refresh(patch);
  }
});
function update(patch: Partial<SpeechPreferences>) {
  Object.assign(pending, patch);
  saves.schedule();
  // Language, shortcut and permission policy must be effective before the next recording.
  void saves.flush();
}
async function refresh(patch?: Partial<SpeechPreferences>) {
  if (!bridge || saving.value) return;
  const current = ++revision;
  saving.value = !!patch;
  try {
    const result = patch ? await bridge.request('configure', patch) : await bridge.request('info');
    if (revision !== current) return;
    error.value = result.error ? t(`speech.errors.${result.error}`) : '';
    if (!result.error) info.value = result;
  } catch {
    if (revision === current)
      error.value = t(patch ? 'speech.errors.save' : 'speech.errors.unavailable');
  } finally {
    if (revision === current) saving.value = false;
  }
}
async function authorize(service: 'speech' | 'microphone') {
  if (!bridge || requesting.value || !info.value) return;
  const item = permissions.value.find(({ key }) => key === service);
  if (!item?.action) return;
  requesting.value = true;
  try {
    if (item.action === 'openPrivacy') {
      await bridge.request('privacy', service);
      return;
    }
    const result = await bridge.request('authorize', service);
    if (disposed) return;
    if (result.error) error.value = t(`speech.errors.${result.error}`);
    else await refresh();
  } catch {
    if (!disposed) error.value = t('speech.errors.unavailable');
  } finally {
    requesting.value = false;
  }
}
function reload() {
  void refresh();
}
function cancelKey() {
  modifier = '';
  capturing.value = false;
}
function choose(shortcut: string) {
  cancelKey();
  update({ shortcut });
}
function keydown(e: KeyboardEvent) {
  if (!capturing.value) return;
  if (e.key === 'Tab') {
    cancelKey();
    return;
  }
  e.preventDefault();
  e.stopImmediatePropagation();
  if (e.repeat || e.isComposing) return;
  if (e.key === 'Escape') {
    cancelKey();
    return;
  }
  const key = shortcutFor(e);
  modifier = '';
  if (/^(Alt|Control|Meta|Shift)(Left|Right)$/.test(key)) modifier = key;
  else if (key) choose(key);
}
function keyup(e: KeyboardEvent) {
  if (capturing.value && modifier && modifier === e.code) choose(modifier);
}
const stopVisibility = onViewVisibilityChange((visible) => {
  if (visible) reload();
});
onMounted(() => {
  unsubscribe = bridge?.listen((event) => {
    if (event.type === 'preferences') reload();
    if (event.type === 'fn-down' && capturing.value) choose('Fn');
  });
  window.addEventListener('focus', reload);
  window.addEventListener('keydown', keydown, true);
  window.addEventListener('keyup', keyup, true);
  reload();
});
onBeforeUnmount(() => {
  disposed = true;
  void saves.flush();
  revision++;
  stopVisibility();
  unsubscribe?.();
  window.removeEventListener('focus', reload);
  window.removeEventListener('keydown', keydown, true);
  window.removeEventListener('keyup', keyup, true);
});
</script>

<template>
  <section class="stg-page" :aria-busy="saving">
    <p v-if="error && !info" role="alert">{{ error }}</p>
    <template v-if="info && prefs">
      <div class="stg-card">
        <button
          class="stg-toggle-row"
          type="button"
          role="switch"
          :disabled="saving"
          :aria-checked="prefs.enabled"
          @click="update({ enabled: !prefs.enabled })"
        >
          <span class="stg-row-copy"
            ><span class="stg-row-title">{{ t('speech.enabled') }}</span
            ><span class="stg-row-desc">{{ t('speech.description') }}</span></span
          >
          <UiSwitch decorative :checked="prefs.enabled" />
        </button>
        <div class="stg-select-row">
          <span class="stg-row-copy"
            ><span class="stg-row-title">{{ t('speech.language') }}</span>
            <span v-if="info.local || prefs.local" class="stg-row-desc">{{
              t(info.local ? 'speech.supported' : 'speech.errors.offline')
            }}</span>
          </span>
          <UiSelect
            :model-value="prefs.language || 'system'"
            :options="languages"
            :label="t('speech.language')"
            :disabled="saving"
            align-end
            @update:model-value="
              (language) => update({ language: language === 'system' ? '' : language })
            "
          />
        </div>
        <button
          class="stg-toggle-row"
          type="button"
          role="switch"
          :disabled="saving"
          :aria-checked="prefs.local"
          @click="update({ local: !prefs.local })"
        >
          <span class="stg-row-copy"
            ><span class="stg-row-title">{{ t('speech.local') }}</span
            ><span class="stg-row-desc">{{ t('speech.localDescription') }}</span></span
          >
          <UiSwitch decorative :checked="prefs.local" />
        </button>
        <div class="stg-select-row">
          <span class="stg-row-copy"
            ><span class="stg-row-title">{{ t('speech.shortcut') }}</span
            ><span class="stg-row-desc">{{
              t(capturing ? 'speech.keyHint' : 'speech.shortcutHint')
            }}</span></span
          >
          <button
            class="stg-secondary-button speech-key"
            type="button"
            :disabled="saving"
            :aria-pressed="capturing"
            @blur="cancelKey"
            @click="capturing = !capturing"
          >
            {{ capturing ? t('speech.waitKey') : shortcutLabel(prefs.shortcut) }}
          </button>
          <button
            v-if="prefs.shortcut !== 'Fn'"
            class="stg-secondary-button"
            type="button"
            :disabled="saving"
            @click="choose('Fn')"
          >
            {{ t('speech.reset') }}
          </button>
        </div>
      </div>
      <div class="stg-section-divider">
        <span class="stg-section-divider__label"
          >{{ t('speech.permissions') }}<UiErrorIndicator :message="error"
        /></span>
      </div>
      <p v-if="!info.declared" role="alert">{{ t('speech.errors.usage') }}</p>
      <div class="stg-card">
        <div v-for="item in permissions" :key="item.key" class="stg-select-row">
          <span class="stg-row-copy"
            ><span class="stg-row-title">{{ item.label }}</span
            ><span class="stg-row-desc">{{ item.state }}</span></span
          >
          <button
            v-if="item.action"
            type="button"
            class="stg-secondary-button"
            :disabled="requesting"
            @click="authorize(item.key)"
          >
            {{ t(`speech.${item.action}`) }}
          </button>
        </div>
      </div>
    </template>
    <p v-else-if="!error" role="status">{{ t('common.loading') }}</p>
  </section>
</template>
<style scoped>
.speech-key {
  min-width: 76px;
  font-variant-numeric: tabular-nums;
}
[role='alert'] {
  color: var(--text-secondary);
  font-size: 13px;
}
</style>
