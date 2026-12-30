<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue';
import UiIcon from '@/components/ui/UiIcon.vue';
import MediaSeek from './MediaSeek.vue';
import MediaVolume from './MediaVolume.vue';
import { activate, envelope, release } from './playback';
import type { MediaItem } from './media';

const props = defineProps<{ item: MediaItem & { url: string } }>();
const root = ref<HTMLElement>();
const player = ref<HTMLMediaElement>();
const video = props.item.kind === 'video';
const playing = ref(false);
const failed = ref(false);
const noCover = ref(false);
const second = ref(0);
const duration = ref(0);
const rate = ref(1);
const peaks = ref<number[]>([]);
const controller = new AbortController();
let observer: IntersectionObserver | undefined;
let requested = false;
let dismissVolume = false;

function clock(seconds: number) {
  return `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, '0')}`;
}
function metadata() {
  const el = player.value;
  if (!el) return;
  duration.value = Number.isFinite(el.duration) ? el.duration : 0;
  if (!video && !el.paused && !requested && duration.value > 0 && duration.value <= 600) {
    requested = true;
    void envelope(props.item.url, controller.signal)
      .then((v) => (peaks.value = v))
      .catch(() => {});
  }
}
function started() {
  playing.value = true;
  metadata();
}
function load() {
  observer?.disconnect();
  if (player.value && !player.value.hasAttribute('src')) player.value.src = props.item.url;
}
function checkVolume() {
  // UiPopover handles outside presses in capture phase, before Vue updates the trigger.
  dismissVolume = !!root.value?.querySelector('.volume-trigger[aria-expanded="true"]');
}
async function toggle(event: MouseEvent) {
  if (event.target === player.value && dismissVolume) {
    dismissVolume = false;
    return;
  }
  const el = player.value;
  if (!el) return;
  if (!el.paused) return el.pause();
  load();
  activate(el);
  try {
    await el.play();
  } catch (err) {
    if ((err as Error).name !== 'AbortError') failed.value = true;
  }
}
function speed() {
  const rates = [1, 1.25, 1.5, 2, 0.75];
  const el = player.value;
  if (!el) return;
  rate.value = rates[(rates.indexOf(rate.value) + 1) % rates.length];
  el.defaultPlaybackRate = el.playbackRate = rate.value;
}
onMounted(() => {
  observer = new IntersectionObserver(
    (records) => {
      if (records.some((record) => record.isIntersecting)) load();
    },
    { rootMargin: '400px' }
  );
  observer.observe(root.value!);
});
onBeforeUnmount(() => {
  observer?.disconnect();
  controller.abort();
  if (player.value) release(player.value);
});
</script>
<template>
  <div
    ref="root"
    class="player"
    :class="{ film: video, covered: !video && item.poster && !noCover }"
  >
    <component
      :is="video ? 'video' : 'audio'"
      ref="player"
      preload="metadata"
      playsinline
      :poster="video ? item.poster || undefined : undefined"
      @pointerdown="checkVolume"
      @click="toggle"
      @loadedmetadata="metadata"
      @durationchange="metadata"
      @play="started"
      @pause="playing = false"
      @ended="playing = false"
      @error="failed = true"
    />
    <img
      v-if="!video && item.poster && !noCover"
      class="art"
      :src="item.poster"
      alt=""
      loading="lazy"
      @error="noCover = true"
    />
    <div v-if="failed" class="unavailable">{{ $t('overlay.mediaError') }}</div>
    <div v-else class="controls">
      <button
        class="play-toggle"
        type="button"
        :aria-label="$t(playing ? 'overlay.mediaPause' : 'overlay.mediaPlay')"
        @click="toggle"
      >
        <UiIcon :name="playing ? 'media-pause' : 'media-play'" />
      </button>
      <div class="detail">
        <div v-if="!video && item.name" class="title">{{ item.name }}</div>
        <MediaSeek :player="player" :duration="duration" :peaks="peaks" @second="second = $event" />
        <div class="time">
          <span>{{ clock(second) }}</span>
          <span v-if="video && duration"> / </span>
          <span v-if="duration">{{ clock(duration) }}</span>
        </div>
      </div>
      <button
        type="button"
        class="speed"
        :aria-label="`${$t('overlay.mediaSpeed')} ${rate}×`"
        @click="speed"
      >
        {{ rate }}×
      </button>
      <MediaVolume v-if="video" :player="player" />
    </div>
  </div>
</template>
<style scoped>
.player {
  --button-size: 32px;
  --speed-width: 40px;
  --gap: 10px;
  position: relative;
  display: flex;
  align-items: center;
  gap: var(--gap);
  min-width: 0;
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
}
.covered {
  padding: 11px 8px 11px 12px;
  background: var(--surface-soft);
  border-radius: 13px;
}
.player img.art {
  flex: none;
  width: 56px;
  height: 56px;
  margin: 0;
  border: 0;
  border-radius: 8px;
  object-fit: cover;
}
.controls {
  display: grid;
  flex: 1;
  grid-template-columns: var(--button-size) minmax(0, 1fr) var(--speed-width);
  align-items: center;
  gap: var(--gap);
  min-width: 0;
}
.detail {
  min-width: 0;
}
.title {
  height: 19px;
  line-height: 19px;
  text-align: left;
  font-size: 13px;
  font-weight: 550;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.time {
  display: flex;
  justify-content: space-between;
  align-items: center;
  white-space: nowrap;
  font-size: 12px;
  line-height: 17px;
  height: 19px;
  color: var(--text-secondary);
}
.controls button {
  display: grid;
  place-items: center;
  width: 100%;
  height: var(--button-size);
  padding: 0;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: inherit;
  font-family: inherit;
  font-size: 13px;
  font-weight: 550;
  font-variant-numeric: tabular-nums;
  line-height: 1;
  white-space: nowrap;
  cursor: pointer;
  touch-action: manipulation;
}
.play-toggle .ui-icon {
  width: 20px;
  height: 20px;
}
.controls button:focus-visible {
  outline: 2px solid currentColor;
  outline-offset: 2px;
}
.controls button:active {
  opacity: 0.58;
}
.film {
  display: block;
  border-radius: 12px;
  background: var(--surface-soft);
  overflow: hidden;
}
.film video {
  display: block;
  width: 100%;
  max-height: 65vh;
  min-height: 96px;
  object-fit: contain;
  cursor: pointer;
}
.film .detail {
  display: contents;
}
.film .controls {
  grid-template-columns: var(--button-size) minmax(0, 1fr) var(--speed-width) var(--button-size);
  grid-template-rows: 32px 28px;
  gap: 0 5px;
  position: absolute;
  inset: auto 0 0;
  padding: 18px 8px 2px;
  color: var(--lightbox-text);
  background: linear-gradient(
    transparent,
    color-mix(in srgb, var(--media-shade) 59%, transparent) 37%,
    color-mix(in srgb, var(--media-shade) 72%, transparent)
  );
  transition: opacity 155ms cubic-bezier(0.2, 0.7, 0.2, 1);
}
.film .time {
  display: block;
  color: inherit;
  text-align: left;
}
.film .timeline {
  grid-column: 1 / -1;
  grid-row: 2;
  height: 28px;
  margin-inline: 6px;
}
@media (hover: hover) and (pointer: fine) {
  .film:not(:hover) .controls:not(:has(:focus-visible, .dragging, [aria-expanded='true'])) {
    opacity: 0;
    pointer-events: none;
  }
  .controls button:hover {
    background: color-mix(in srgb, currentColor 9%, transparent);
  }
}
@media (hover: none), (pointer: coarse) {
  .player {
    --button-size: 44px;
    --speed-width: 52px;
    --gap: 5px;
  }
  .covered {
    padding: 8px;
  }
  .player img.art {
    width: 48px;
    height: 48px;
  }
  .play-toggle .ui-icon {
    width: 22px;
    height: 22px;
  }
  .film {
    background: transparent;
    border-radius: 0;
  }
  .film video {
    border-radius: 14px;
    background: var(--surface-soft);
  }
  .film .controls {
    position: static;
    grid-template-columns: 44px minmax(0, 1fr) auto 52px;
    grid-template-rows: 44px;
    gap: 6px;
    padding: 4px 0 0;
    background: transparent;
    color: var(--text-primary);
  }
  .film .timeline {
    grid-area: auto;
    margin: 0 4px 0 0;
    height: 44px;
  }
  .film .time {
    color: var(--text-secondary);
  }
  .film :deep(.volume-trigger) {
    display: none;
  }
}
@media (prefers-reduced-motion: reduce) {
  .film .controls {
    transition: none;
  }
}
.unavailable {
  color: var(--text-secondary);
  font-size: 13px;
}
</style>
