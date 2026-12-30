<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';

const props = defineProps<{
  player?: HTMLMediaElement;
  duration: number;
  peaks: number[];
}>();
const emit = defineEmits<{ second: [value: number] }>();
const track = ref<HTMLElement>();
const input = ref<HTMLInputElement>();
const dragging = ref(false);
let visible = false;
let moving = false;
let frame: number | undefined;
let observer: IntersectionObserver | undefined;
let lastSecond = -1;

// Keep frame-rate writes on the track. The rest of the player only needs whole seconds.
function paint(time: number) {
  const limit = props.duration;
  const position = Math.max(0, Math.min(time, limit));
  track.value?.style.setProperty('--played', `${limit ? (position / limit) * 100 : 0}%`);
  if (input.value && !dragging.value) input.value.valueAsNumber = position;
  const second = Math.floor(position);
  if (second !== lastSecond) {
    lastSecond = second;
    emit('second', second);
  }
}
function sync() {
  if (!dragging.value && props.player) paint(props.player.currentTime);
}
function tick() {
  frame = undefined;
  const media = props.player;
  if (!moving || !media || media.paused || media.ended || document.hidden || !visible) return;
  sync();
  frame = requestAnimationFrame(tick);
}
function update() {
  if (frame !== undefined) cancelAnimationFrame(frame);
  sync();
  tick();
}
function onPlayback(event: Event) {
  const media = props.player;
  if (!media) return;
  moving = (event.type === 'playing' || event.type === 'seeked') && !media.paused;
  update();
}
function onTimeUpdate() {
  if (frame === undefined && visible) sync();
}
function seek(event: Event) {
  const value = (event.target as HTMLInputElement).valueAsNumber;
  const media = props.player;
  if (!media || !props.duration) return;
  paint(value);
  media.currentTime = value;
}
function endDrag() {
  // Chromium can leave a range :focus-visible after a pointer drag. Keep keyboard-only focus.
  if (dragging.value && input.value === document.activeElement) input.value?.blur();
  dragging.value = false;
  window.removeEventListener('pointerup', endDrag, true);
  window.removeEventListener('pointercancel', endDrag, true);
  window.removeEventListener('blur', endDrag);
}
function startDrag(event: PointerEvent) {
  if (event.button || !event.isPrimary || !props.duration) return;
  dragging.value = true;
  window.addEventListener('pointerup', endDrag, true);
  window.addEventListener('pointercancel', endDrag, true);
  window.addEventListener('blur', endDrag);
}
watch(
  () => props.player,
  (media, _old, clean) => {
    if (!media) return;
    const events = [
      'playing',
      'pause',
      'waiting',
      'ended',
      'seeking',
      'seeked',
      'error',
      'emptied'
    ];
    for (const name of events) media.addEventListener(name, onPlayback);
    media.addEventListener('timeupdate', onTimeUpdate);
    moving = !media.paused && !media.ended;
    update();
    clean(() => {
      for (const name of events) media.removeEventListener(name, onPlayback);
      media.removeEventListener('timeupdate', onTimeUpdate);
    });
  },
  { immediate: true }
);
watch(() => props.duration, sync, { flush: 'post' });
onMounted(() => {
  observer = new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    update();
  });
  observer.observe(track.value!);
  document.addEventListener('visibilitychange', update);
});
onBeforeUnmount(() => {
  endDrag();
  observer?.disconnect();
  document.removeEventListener('visibilitychange', update);
  if (frame !== undefined) cancelAnimationFrame(frame);
});
</script>

<template>
  <label ref="track" class="timeline" :class="{ wave: peaks.length, dragging }">
    <template v-if="peaks.length">
      <span v-for="layer in ['bars', 'played']" :key="layer" :class="layer" aria-hidden="true">
        <i v-for="(peak, i) in peaks" :key="i" :style="{ height: peak + '%' }" />
      </span>
    </template>
    <span v-else class="track" aria-hidden="true" />
    <input
      ref="input"
      type="range"
      min="0"
      :max="duration"
      step="0.001"
      value="0"
      :disabled="!duration"
      :aria-label="$t('overlay.mediaSeek')"
      @pointerdown="startDrag"
      @input="seek"
    />
  </label>
</template>

<style scoped>
.timeline {
  --played: 0%;
  position: relative;
  display: grid;
  align-items: center;
  height: 30px;
  min-width: 0;
  border-radius: 4px;
}
.track {
  height: 3px;
  border-radius: 2px;
  background: linear-gradient(
    to right,
    currentColor var(--played),
    color-mix(in srgb, currentColor 28%, transparent) var(--played)
  );
}
.timeline::after {
  content: '';
  position: absolute;
  left: var(--played);
  top: 50%;
  width: 9px;
  height: 9px;
  border-radius: 50%;
  background: currentColor;
  transform: translate(-50%, -50%);
  pointer-events: none;
}
.timeline:not(.wave):is(.dragging, :has(:focus-visible))::after {
  width: 12px;
  height: 12px;
}
.wave::after {
  width: 1.6px;
  height: 26px;
  border-radius: 2px;
}
.timeline input {
  appearance: none;
  margin: 0;
  padding: 0;
  border: 0;
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  opacity: 0;
  cursor: pointer;
  touch-action: none;
}
.timeline input::-webkit-slider-thumb {
  appearance: none;
  width: 1px;
  height: 100%;
}
.timeline input::-moz-range-thumb {
  width: 1px;
  border: none;
}
.timeline:has(:focus-visible) {
  outline: 2px solid currentColor;
  outline-offset: 2px;
}
.bars,
.played {
  position: absolute;
  inset: 2px 0;
  display: flex;
  align-items: center;
  gap: min(1px, 0.4%);
  pointer-events: none;
}
.wave i {
  flex: 1;
  min-width: 0;
  background: currentColor;
  border-radius: 2px;
}
.bars {
  opacity: 0.23;
}
.played {
  clip-path: inset(0 calc(100% - var(--played)) 0 0);
}
</style>
