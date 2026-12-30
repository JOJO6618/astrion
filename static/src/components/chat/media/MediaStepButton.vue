<script setup lang="ts">
import UiIcon from '@/components/ui/UiIcon.vue';

defineProps<{ previous?: boolean; large?: boolean }>();
</script>

<template>
  <button
    type="button"
    class="media-step"
    :class="{ previous, large }"
    :aria-label="$t(previous ? 'overlay.mediaPrevious' : 'overlay.mediaNext')"
  >
    <UiIcon name="chevron-down" />
  </button>
</template>

<style scoped>
.media-step {
  position: absolute;
  z-index: 1;
  top: 50%;
  right: 8px;
  transform: translateY(-50%);
  display: grid;
  place-items: center;
  width: 32px;
  height: 32px;
  padding: 0;
  border: 0;
  border-radius: 50%;
  background: var(--overlay-scrim);
  color: var(--lightbox-text);
  cursor: pointer;
}
.media-step.previous {
  left: 8px;
  right: auto;
}
.media-step.large {
  width: 44px;
  height: 44px;
}
.media-step .ui-icon {
  width: 20px;
  height: 20px;
  transform: rotate(-90deg);
}
.large .ui-icon {
  width: 24px;
  height: 24px;
}
.previous .ui-icon {
  transform: rotate(90deg);
}
.media-step:focus-visible {
  outline: 2px solid currentColor;
  outline-offset: 2px;
}
@media (hover: hover) and (pointer: fine) {
  .media-step:hover {
    background: color-mix(in srgb, var(--overlay-scrim) 68%, var(--media-shade));
  }
}
</style>
