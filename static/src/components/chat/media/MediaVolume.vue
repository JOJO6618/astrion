<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import UiIcon from '@/components/ui/UiIcon.vue';
import UiPopover from '@/components/ui/UiPopover.vue';

const props = defineProps<{ player?: HTMLMediaElement }>();
const trigger = ref<HTMLButtonElement>();
const popup = ref<HTMLElement>();
const open = ref(false);
const muted = ref(false);
const level = ref(1);
const audible = computed(() => !muted.value && level.value > 0);
let lastVolume = 1;
let adjusting = false;
let keyboardOpen = false;

watch(
  () => props.player,
  (media, _old, clean) => {
    if (!media) return;
    function refresh() {
      if (!media) return;
      muted.value = media.muted;
      level.value = media.volume;
      if (media.volume > 0) lastVolume = media.volume;
    }
    refresh();
    media.addEventListener('volumechange', refresh);
    clean(() => media.removeEventListener('volumechange', refresh));
  },
  { immediate: true }
);
function mute() {
  const el = props.player;
  if (!el) return;
  const silent = el.muted || !el.volume;
  if (!el.volume) el.volume = lastVolume;
  el.muted = !silent;
}
function adjust(event: Event) {
  const el = props.player;
  if (!el) return;
  el.volume = (event.target as HTMLInputElement).valueAsNumber;
  el.muted = !el.volume;
  level.value = el.volume;
  muted.value = el.muted;
}
function close(restore = false) {
  open.value = false;
  adjusting = false;
  if (restore) trigger.value?.focus({ preventScroll: true });
}
function toggle(event: MouseEvent) {
  if (open.value) return close(true);
  keyboardOpen = event.detail === 0;
  if (trigger.value && trigger.value.getBoundingClientRect().top < 112) {
    trigger.value.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
  }
  open.value = true;
}
function leave(event: PointerEvent) {
  if (event.pointerType !== 'mouse' || adjusting || keyboardOpen) return;
  const to = event.relatedTarget as Node | null;
  if (popup.value?.parentElement?.contains(to) || trigger.value?.closest('.film')?.contains(to))
    return;
  close();
}
function release(event: PointerEvent) {
  if (!adjusting) return;
  adjusting = false;
  if (event.pointerType !== 'mouse') return;
  const to = document.elementFromPoint(event.clientX, event.clientY);
  if (!popup.value?.parentElement?.contains(to) && !trigger.value?.closest('.film')?.contains(to))
    close();
}
function blur() {
  close();
}
// Include the popover padding in the region. Its root is teleported outside the film.
watch(popup, (content, _old, clean) => {
  const panel = content?.parentElement;
  if (!panel) return;
  panel.addEventListener('pointerleave', leave);
  clean(() => panel.removeEventListener('pointerleave', leave));
});
watch(open, (show, _was, clean) => {
  const film = trigger.value?.closest<HTMLElement>('.film');
  if (!show || !film) return;
  film.addEventListener('pointerleave', leave);
  window.addEventListener('pointerup', release, true);
  window.addEventListener('pointercancel', release, true);
  window.addEventListener('blur', blur);
  clean(() => {
    film.removeEventListener('pointerleave', leave);
    window.removeEventListener('pointerup', release, true);
    window.removeEventListener('pointercancel', release, true);
    window.removeEventListener('blur', blur);
  });
});
onBeforeUnmount(() => close());
</script>

<template>
  <button
    ref="trigger"
    type="button"
    class="volume-trigger"
    :aria-label="$t('overlay.mediaVolume')"
    :aria-expanded="open"
    aria-haspopup="dialog"
    @click="toggle"
  >
    <UiIcon :name="audible ? 'volume-on' : 'volume-off'" />
  </button>
  <UiPopover
    :open="open"
    :anchor="trigger"
    :label="$t('overlay.mediaVolume')"
    role="dialog"
    center-above
    :min-width="42"
    :max-height="154"
    @close="close"
  >
    <div
      ref="popup"
      class="volume-popup"
      @keydown="keyboardOpen = true"
      @pointerdown="keyboardOpen = false"
    >
      <button
        type="button"
        :aria-label="$t('overlay.mediaMute')"
        :aria-pressed="!audible"
        @click="mute"
      >
        <UiIcon :name="audible ? 'volume-off' : 'volume-on'" />
      </button>
      <label class="volume" :style="{ '--volume': `${audible ? level * 100 : 0}%` }">
        <span aria-hidden="true" />
        <input
          type="range"
          min="0"
          max="1"
          step="0.01"
          :value="audible ? level : 0"
          aria-orientation="vertical"
          :aria-label="$t('overlay.mediaVolume')"
          :aria-valuetext="`${audible ? Math.round(level * 100) : 0}%`"
          @input="adjust"
          @pointerdown="adjusting = true"
          @keydown.space.prevent="mute"
          @keydown.enter.prevent="mute"
        />
      </label>
    </div>
  </UiPopover>
</template>

<style scoped>
.volume-trigger,
.volume-popup button {
  display: grid;
  place-items: center;
  width: 32px;
  height: 32px;
  padding: 0;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: inherit;
  cursor: pointer;
  flex: none;
}
.volume-trigger[aria-expanded='true'] {
  background: color-mix(in srgb, currentColor 14%, transparent);
}
@media (hover: hover) and (pointer: fine) {
  .volume-trigger:hover,
  .volume-popup button:hover {
    background: color-mix(in srgb, currentColor 9%, transparent);
  }
}
.volume-popup {
  display: flex;
  flex-direction: column;
  height: 144px;
  min-height: 0;
}
.volume {
  position: relative;
  display: grid;
  justify-items: center;
  margin-block: 8px;
  flex: 1;
  min-height: 0;
}
.volume span {
  width: 4px;
  border-radius: 2px;
  background: linear-gradient(
    to top,
    currentColor var(--volume),
    color-mix(in srgb, currentColor 18%, transparent) var(--volume)
  );
}
.volume::after {
  position: absolute;
  content: '';
  left: 50%;
  bottom: var(--volume);
  transform: translate(-50%, 50%);
  width: 10px;
  height: 10px;
  background: currentColor;
  border-radius: 50%;
  pointer-events: none;
}
.volume input {
  appearance: none;
  writing-mode: vertical-lr;
  direction: rtl;
  touch-action: none;
  position: absolute;
  inset: 0;
  opacity: 0;
  cursor: ns-resize;
  margin: 0;
  padding: 0;
  width: 100%;
  height: 100%;
}
.volume input::-webkit-slider-thumb {
  appearance: none;
  width: 100%;
  height: 1px;
}
.volume:has(:focus-visible),
.volume-popup button:focus-visible {
  outline: 2px solid var(--text-secondary);
  border-radius: 6px;
}
</style>
