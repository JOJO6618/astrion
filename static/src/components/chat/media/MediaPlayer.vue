<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { activate, envelope, release } from './playback';
import type { MediaItem } from './media';

const props = defineProps<{ item: MediaItem & { url: string } }>();
const root = ref<HTMLElement>();
const player = ref<HTMLMediaElement>();
const video = props.item.kind === 'video';
const playing = ref(false),
  failed = ref(false),
  muted = ref(false),
  noCover = ref(false);
const position = ref(0),
  duration = ref(0),
  rate = ref(1);
const peaks = ref<number[]>([]);
const volume = ref(1);
function setVolume(event: Event) {
  const el = player.value!;
  el.volume = volume.value = (event.target as HTMLInputElement).valueAsNumber;
  el.muted = muted.value = volume.value === 0;
}
const controller = new AbortController();
let observer: IntersectionObserver | undefined;
let requested = false;
function clock(seconds: number) {
  return `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, '0')}`;
}
function sync() {
  const el = player.value!;
  position.value = el.currentTime;
  duration.value = Number.isFinite(el.duration) ? el.duration : 0;
  if (!video && !el.paused && !requested && duration.value > 0 && duration.value <= 600) {
    requested = true;
    void envelope(props.item.url, controller.signal)
      .then((v) => (peaks.value = v))
      .catch(() => {});
  }
}
async function toggle() {
  const el = player.value!;
  if (!el.paused) return el.pause();
  // Claim playback before play() queues its asynchronous event.
  activate(el);
  try {
    await el.play();
  } catch (err) {
    if ((err as Error).name !== 'AbortError') failed.value = true;
  }
}
function speed() {
  const rates = [1, 1.25, 1.5, 2, 0.75];
  player.value!.playbackRate = rate.value = rates[(rates.indexOf(rate.value) + 1) % rates.length];
}
function fullscreen() {
  if (document.fullscreenElement) void document.exitFullscreen();
  else if (root.value?.requestFullscreen) void root.value.requestFullscreen().catch(() => {});
  else
    (
      player.value as HTMLVideoElement & { webkitEnterFullscreen?: () => void }
    ).webkitEnterFullscreen?.();
}
onMounted(() => {
  const el = player.value!;
  observer = new IntersectionObserver(
    (records) => {
      if (!records.some((record) => record.isIntersecting)) return;
      observer?.disconnect();
      el.src = props.item.url;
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
      @click="toggle"
      @timeupdate="sync"
      @loadedmetadata="sync"
      @durationchange="sync"
      @play="playing = true"
      @pause="playing = false"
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
    <button
      v-else-if="video && !playing && !position"
      class="start"
      :aria-label="$t('overlay.mediaPlay')"
      @click="toggle"
    >
      ▶
    </button>
    <div v-if="!failed" class="body">
      <div v-if="!video && item.name" class="title">{{ item.name }}</div>
      <div class="controls">
        <button
          :aria-label="$t(playing ? 'overlay.mediaPause' : 'overlay.mediaPlay')"
          @click="toggle"
        >
          {{ playing ? 'Ⅱ' : '▶' }}
        </button>
        <label
          class="timeline"
          :class="{ wave: peaks.length }"
          :style="{ '--played': `${duration ? (position / duration) * 100 : 0}%` }"
        >
          <span v-if="peaks.length" class="bars"
            ><i
              v-for="(peak, i) in peaks"
              :key="i"
              :style="{ height: peak + '%' }"
              :class="{ hit: i / peaks.length < position / duration }"
          /></span>
          <input
            type="range"
            min="0"
            :max="duration"
            step="0.01"
            :value="position"
            :disabled="!duration"
            :aria-label="$t('overlay.mediaSeek')"
            @input="player!.currentTime = ($event.target as HTMLInputElement).valueAsNumber"
          />
        </label>
        <span class="time">{{ clock(position) }} / {{ clock(duration) }}</span>
        <button :aria-label="$t('overlay.mediaSpeed')" @click="speed">{{ rate }}×</button>
        <button
          v-if="video"
          :aria-label="$t('overlay.mediaMute')"
          :aria-pressed="muted"
          @click="player!.muted = muted = !muted"
        >
          <svg
            width="17"
            height="17"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
          >
            <path d="M3 9h4l5-5v16l-5-5H3z" />
            <path :d="muted ? 'm16 9 6 6m0-6-6 6' : 'M16 8q4 4 0 8M19 5q7 7 0 14'" />
          </svg>
        </button>
        <label
          v-if="video"
          class="timeline volume"
          :style="{ '--played': `${muted ? 0 : volume * 100}%` }"
        >
          <input
            type="range"
            min="0"
            max="1"
            step="0.05"
            :value="muted ? 0 : volume"
            :aria-label="$t('overlay.mediaVolume')"
            @input="setVolume"
          />
        </label>
        <button v-if="video" :aria-label="$t('overlay.mediaFullscreen')" @click="fullscreen">
          ⛶
        </button>
      </div>
    </div>
  </div>
</template>
<style scoped>
.player {
  position: relative;
  display: flex;
  align-items: center;
  gap: 12px;
  color: var(--text-primary);
  min-height: 44px;
}
.covered {
  background: var(--surface-card);
  padding: 12px;
  border-radius: 14px;
  border: 1px solid var(--border-default);
}
.player img.art {
  width: 56px;
  height: 56px;
  min-width: 0;
  border-radius: 8px;
  margin: 0;
  object-fit: cover;
}
.body {
  flex: 1;
  min-width: 0;
}
.title {
  text-align: left;
  font-size: 14px;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.film {
  background: var(--surface-card);
  display: grid;
  overflow: hidden;
  border-radius: 12px;
  min-height: 160px;
}
.film video {
  width: 100%;
  display: block;
  max-height: 65vh;
  cursor: pointer;
}
.film .body {
  position: absolute;
  bottom: 0;
  inset-inline: 0;
  padding: 6px;
  color: var(--lightbox-text);
  background: var(--overlay-scrim);
}
.film:fullscreen video {
  height: 100%;
  max-height: none;
}
.controls {
  display: flex;
  gap: 5px;
  align-items: center;
  font-size: 12px;
  flex-wrap: wrap;
}
.time {
  font-variant-numeric: tabular-nums;
  font-size: 11px;
}
button {
  display: grid;
  place-items: center;
  color: inherit;
  font: inherit;
  border: 0;
  background: transparent;
  min-width: 30px;
  height: 34px;
  padding: 0 4px;
  cursor: pointer;
}
.start {
  position: absolute;
  top: 50%;
  left: 50%;
  transform: translate(-50%, -50%);
  background: var(--overlay-scrim);
  color: var(--lightbox-text);
  border-radius: 50%;
  width: 48px;
  height: 48px;
}
.timeline {
  display: grid;
  align-items: center;
  flex: 1;
  min-width: 54px;
  position: relative;
  height: 32px;
}
.timeline:not(.wave)::before {
  content: '';
  height: 3px;
  border-radius: 2px;
  background: linear-gradient(
    90deg,
    currentColor var(--played),
    color-mix(in srgb, currentColor 25%, transparent) var(--played)
  );
}
.timeline input {
  appearance: none;
  margin: 0;
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  opacity: 0;
  cursor: pointer;
}
.timeline.volume {
  flex: 0 0 54px;
}
@container (max-width: 370px) {
  .volume {
    display: none;
  }
}
.timeline:focus-within {
  outline: 2px solid var(--accent);
}
.bars {
  display: flex;
  gap: 1px;
  height: 27px;
  align-items: center;
}
.bars i {
  flex: 1;
  background: currentColor;
  opacity: 0.28;
  border-radius: 2px;
}
.bars .hit {
  opacity: 1;
}
.unavailable {
  font-size: 13px;
  color: var(--text-secondary);
  padding: 10px;
}
</style>
