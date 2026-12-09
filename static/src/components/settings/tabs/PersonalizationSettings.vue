<script setup lang="ts">
import { computed } from 'vue';
import UiSelect from '@/components/ui/UiSelect.vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';
import { currentLocale, t } from '@/locales';
import { replyLanguageOptions } from '@/utils/replyLanguages';
import { usePersonalizationStore } from '@/stores/personalization';

const personalization = usePersonalizationStore();
const form = computed(() => personalization.form);

const textFields = [
  { key: 'self_identify', label: 'selfIdentify' },
  { key: 'user_name', label: 'userName' },
  { key: 'profession', label: 'profession' },
  { key: 'tone', label: 'tone' }
] as const;

const preferences = [
  {
    key: 'communication_style',
    label: 'communicationStyle',
    choices: [
      ['default', 'communicationDefault'],
      ['human_like', 'communicationHumanLike'],
      ['auto', 'communicationAuto']
    ]
  },
  {
    key: 'conversation_continuity',
    label: 'conversationContinuity',
    choices: [
      ['high', 'continuityHigh'],
      ['medium', 'continuityMedium'],
      ['low', 'continuityLow']
    ]
  },
  {
    key: 'morality_level',
    label: 'morality',
    choices: [
      ['low', 'continuityLow', 'moralityLowDesc'],
      ['medium', 'continuityMedium', 'moralityMediumDesc'],
      ['high', 'continuityHigh', 'moralityHighDesc']
    ]
  },
  {
    key: 'adult_content_restriction',
    label: 'adultContent',
    choices: [
      ['none', 'adultContentNone'],
      ['low', 'continuityLow', 'adultContentLowDesc'],
      ['medium', 'continuityMedium', 'adultContentMediumDesc'],
      ['high', 'continuityHigh', 'adultContentHighDesc']
    ]
  }
] as const;

const selects = computed(() =>
  preferences.map(({ key, label, choices }) => ({
    key,
    label,
    options: choices.map(([value, title, description]) => ({
      value,
      label: t(`personalization.${title}`),
      description: t(`personalization.${description ?? `${title}Desc`}`)
    }))
  }))
);
const languages = computed(() =>
  replyLanguageOptions(currentLocale.value, form.value.reply_language)
);
const toneOptions = computed(() =>
  personalization.tonePresets.map((tone) => ({ value: tone, label: tone }))
);
</script>

<template>
  <section class="stg-page">
    <div class="stg-card">
      <label class="stg-toggle-row">
        <span class="stg-row-copy">
          <span class="stg-row-title">{{ $t('personalization.preferencesTitle') }}</span>
          <span class="stg-row-desc">{{ $t('personalization.preferencesDesc') }}</span>
        </span>
        <input
          type="checkbox"
          :checked="form.enabled"
          :disabled="personalization.toggleUpdating"
          @change="personalization.toggleEnabled()"
        />
        <UiSwitch decorative :checked="form.enabled" />
      </label>
      <div class="stg-select-row">
        <span class="stg-row-copy">
          <span class="stg-row-title">{{ $t('personalization.replyLanguageTitle') }}</span>
          <span class="stg-row-desc">{{ $t('personalization.replyLanguageDesc') }}</span>
        </span>
        <UiSelect
          :model-value="form.reply_language"
          :options="languages"
          :label="$t('personalization.replyLanguageTitle')"
          align-end
          @update:model-value="
            (value) => personalization.updateField({ key: 'reply_language', value })
          "
        />
      </div>
      <label v-for="field in textFields" :key="field.key" class="stg-input-row">
        <span class="stg-row-copy">
          <span class="stg-row-title">{{ $t(`personalization.${field.label}Title`) }}</span>
          <span class="stg-row-desc">{{ $t(`personalization.${field.label}Desc`) }}</span>
        </span>
        <input
          type="text"
          :value="form[field.key]"
          maxlength="20"
          :placeholder="$t(`personalization.${field.label}Placeholder`)"
          @input="
            personalization.updateField({
              key: field.key,
              value: ($event.target as HTMLInputElement).value
            })
          "
          @focus="personalization.clearFeedback()"
        />
      </label>
      <div class="stg-select-row">
        <span class="stg-row-copy">
          <span class="stg-row-title">{{ $t('personalization.tonePresetTitle') }}</span>
          <span class="stg-row-desc">{{ $t('personalization.tonePresetDesc') }}</span>
        </span>
        <UiSelect
          :model-value="form.tone"
          :options="toneOptions"
          :label="$t('personalization.tonePresetTitle')"
          :placeholder="$t('personalization.tonePresetPlaceholder')"
          align-end
          @update:model-value="personalization.applyTonePreset"
        />
      </div>
      <label class="stg-toggle-row">
        <span class="stg-row-copy">
          <span class="stg-row-title">{{ $t('personalization.useCustomNamesTitle') }}</span>
          <span class="stg-row-desc">{{ $t('personalization.useCustomNamesDesc') }}</span>
        </span>
        <input
          type="checkbox"
          :checked="form.use_custom_names"
          @change="
            personalization.updateField({
              key: 'use_custom_names',
              value: ($event.target as HTMLInputElement).checked
            })
          "
        />
        <UiSwitch decorative :checked="form.use_custom_names" />
      </label>
      <div v-for="select in selects" :key="select.key" class="stg-select-row">
        <span class="stg-row-copy">
          <span class="stg-row-title">{{ $t(`personalization.${select.label}Title`) }}</span>
          <span class="stg-row-desc">{{ $t(`personalization.${select.label}Desc`) }}</span>
        </span>
        <UiSelect
          :model-value="form[select.key]"
          :options="select.options"
          :label="$t(`personalization.${select.label}Title`)"
          align-end
          @update:model-value="(value) => personalization.updateField({ key: select.key, value })"
        />
      </div>
      <label class="stg-textarea-row">
        <span class="stg-row-copy">
          <span class="stg-row-title">{{ $t('personalization.considerationsTitle') }}</span>
          <span class="stg-row-desc">{{ $t('personalization.considerationsDesc') }}</span>
        </span>
        <textarea
          :value="form.considerations"
          :placeholder="$t('personalization.considerationsPlaceholder')"
          rows="6"
          maxlength="2000"
          @input="
            personalization.updateConsiderations(($event.target as HTMLTextAreaElement).value)
          "
          @focus="personalization.clearFeedback()"
        ></textarea>
      </label>
    </div>
  </section>
</template>
