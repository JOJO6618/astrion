<script setup lang="ts">
import { t } from '@/locales';
import UiSelect from '@/components/ui/UiSelect.vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';
import type { SiteChange, SiteRules } from './types';

const props = defineProps<{
  defaults: SiteRules;
  origin: string | null;
  rules?: SiteRules;
  compact?: boolean;
  canReset?: boolean;
}>();
const emit = defineEmits<{ change: [change: SiteChange] }>();
const binary = (key: string) => key === 'sound' || key === 'popups';
function options(key: string) {
  const choices = (binary(key) ? ['allow', 'block'] : ['ask', 'allow', 'block']).map((value) => ({
    value,
    label: t(`browser.${value}`)
  }));
  if (props.origin) {
    choices.unshift({
      value: 'inherit',
      label: t('browser.inherit', { value: t(`browser.${props.defaults[key]}`) })
    });
  }
  return choices;
}
function change(key: string, value: string) {
  emit('change', { origin: props.origin, key, value });
}
</script>

<template>
  <div class="site-rules" :class="{ 'site-compact': compact }">
    <div v-for="key in Object.keys(defaults)" :key="key" class="site-row">
      <span>{{ $t(`browser.${key}`) }}</span>
      <UiSwitch
        v-if="!origin && binary(key)"
        :label="$t(`browser.${key}`)"
        :checked="defaults[key] === 'allow'"
        @toggle="change(key, defaults[key] === 'allow' ? 'block' : 'allow')"
      />
      <UiSelect
        v-else
        align-end
        :popover-item="compact"
        :label="$t(`browser.${key}`)"
        :model-value="origin ? rules?.[key] || 'inherit' : defaults[key]"
        :options="options(key)"
        @update:model-value="change(key, $event)"
      />
    </div>
    <div v-if="!origin || Object.keys(rules || {}).length" class="site-row site-reset">
      <span>{{ $t(origin ? 'browser.siteReset' : 'browser.defaultReset') }}</span>
      <button
        type="button"
        class="nb-text-button"
        :data-popover-item="compact ? '' : undefined"
        :disabled="!origin && !canReset"
        @click="change('*', 'reset')"
      >
        {{ $t(origin ? 'browser.reset' : 'browser.restoreDefaults') }}
      </button>
    </div>
  </div>
</template>

<style scoped>
.site-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  height: 52px;
  padding: 0 8px;
  font-size: 13px;
}
.site-row > span:first-child {
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.site-row :deep(.ui-select-trigger) {
  background-color: var(--group-card-control);
  max-width: min(240px, 60%);
}
.site-compact .site-row {
  height: 42px;
}
.site-reset .nb-text-button {
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
}
.site-reset .nb-text-button:disabled {
  cursor: default;
  opacity: 0.4;
}
.site-reset .nb-text-button:focus-visible {
  outline: 2px solid var(--text-secondary);
  outline-offset: 2px;
}
</style>
