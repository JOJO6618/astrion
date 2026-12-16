<script setup lang="ts">
import { ref, watchPostEffect } from 'vue';
import type { VoiceInput } from '@/composables/useVoiceInput';
const props = defineProps<{ voice: VoiceInput }>();
const end = ref<HTMLElement>();
watchPostEffect(() => {
  if (!props.voice.active || !end.value) return;
  const container = end.value.parentElement!;
  if (props.voice.live || props.voice.before) {
    const bottom = end.value.offsetTop + end.value.offsetHeight;
    if (
      bottom > container.scrollTop + container.clientHeight ||
      end.value.offsetTop < container.scrollTop
    )
      container.scrollTop = bottom - container.clientHeight;
  }
});
</script>
<template>
  <div class="voice-preview" role="status">
    <span>{{ voice.before }}</span
    ><span class="interim">{{
      voice.live || (!voice.before && !voice.after ? $t(`speech.${voice.phase}`) : '')
    }}</span
    ><span ref="end" aria-hidden="true">&#8203;</span><span>{{ voice.after }}</span>
  </div>
</template>
<style scoped>
.voice-preview {
  position: relative;
  min-width: 0;
  flex: 1;
  max-height: min(10lh, 30dvh);
  overflow-y: auto;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
  color: var(--text-primary);
  scrollbar-width: thin;
}
.interim {
  color: var(--text-secondary);
  text-decoration: underline dotted;
  text-underline-offset: 4px;
}
</style>
