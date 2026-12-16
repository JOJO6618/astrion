<script setup lang="ts">
import UiIcon from '@/components/ui/UiIcon.vue';
import type { VoiceInput } from '@/composables/useVoiceInput';
import VoiceLevels from './VoiceLevels.vue';

defineProps<{ voice: VoiceInput; bar?: boolean }>();
</script>

<template>
  <div v-if="bar && voice.active" class="voice-bar" role="group" :aria-label="$t('speech.enabled')">
    <button
      type="button"
      class="voice-action"
      data-voice-cancel
      :aria-label="$t('speech.cancel')"
      @click="voice.cancel()"
    >
      <UiIcon name="x" />
    </button>
    <VoiceLevels :level="voice.phase === 'recording' ? voice.level : 0" />
    <time>{{ voice.time }}</time>
    <button
      type="button"
      class="voice-action voice-confirm"
      :disabled="voice.phase !== 'recording'"
      :aria-label="$t(voice.phase === 'recording' ? 'speech.confirm' : `speech.${voice.phase}`)"
      @click="voice.confirm()"
    >
      <UiIcon v-if="voice.phase === 'recording'" name="check" />
      <span v-else class="voice-spinner" aria-hidden="true" />
    </button>
  </div>
  <button
    v-else-if="!bar && voice.enabled && !voice.active"
    type="button"
    class="voice-action voice-mic"
    :disabled="voice.disabled"
    :aria-label="$t('speech.start', { key: voice.shortcut })"
    @mousedown.prevent
    @click="voice.start()"
  >
    <UiIcon name="mic" />
  </button>
</template>

<style scoped>
.voice-action {
  appearance: none;
  display: grid;
  place-items: center;
  flex: none;
  width: 32px;
  height: 32px;
  border: 0;
  border-radius: 8px;
  padding: 0;
  color: var(--text-secondary);
  background: transparent;
  cursor: pointer;
}
.voice-action:hover:not(:disabled) {
  color: var(--text-primary);
  background: var(--hover-bg);
}
.voice-action:disabled {
  cursor: default;
  opacity: 0.55;
}
.voice-action .ui-icon {
  width: 18px;
  height: 18px;
}
.voice-mic .ui-icon {
  width: 20px;
  height: 20px;
}
.voice-bar {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
  animation: speech-in 150ms ease-out;
}
.voice-bar time {
  color: var(--text-secondary);
  font-size: 13px;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.voice-bar .voice-confirm {
  background: var(--text-primary);
  color: var(--surface-base);
}
.voice-bar .voice-confirm:hover:not(:disabled) {
  background: var(--text-secondary);
  color: var(--surface-base);
}
.voice-spinner {
  width: 12px;
  height: 12px;
  border: 1.5px solid currentColor;
  border-right-color: transparent;
  border-radius: 50%;
  animation: speech-spin 0.8s linear infinite;
}
@keyframes speech-spin {
  to {
    transform: rotate(360deg);
  }
}
@keyframes speech-in {
  from {
    opacity: 0;
  }
}
@media (prefers-reduced-motion: reduce) {
  .voice-bar,
  .voice-spinner {
    animation: none;
  }
}
</style>
