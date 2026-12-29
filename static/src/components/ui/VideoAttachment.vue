<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import UiIcon from './UiIcon.vue';

const props = defineProps<{ src: string }>();
const emit = defineEmits<{ loaded: [] }>();
const tile = ref<HTMLButtonElement>();
const poster = ref('');
const seconds = ref(0);
const dialog = ref<HTMLDialogElement>();
const player = ref<HTMLVideoElement>();
const broken = ref(false);
const duration = computed(() => {
  const total = Math.max(1, Math.round(seconds.value));
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${Math.floor(total / 60)}:${pad(total % 60)}`;
});

function close() {
  player.value?.pause();
  player.value?.removeAttribute('src');
  player.value?.load();
  dialog.value?.close();
}
function play() {
  if (!player.value || !props.src) return;
  broken.value = false;
  dialog.value?.showModal();
  player.value.src = props.src;
  void player.value.play().catch(() => {
    if (dialog.value?.open && player.value?.error) broken.value = true;
  });
}
onBeforeUnmount(close);
watch(
  [tile, () => props.src],
  ([element, src], _, cleanup) => {
    close();
    poster.value = '';
    seconds.value = 0;
    if (!element || !src) return;
    const abort = new AbortController();
    const observer = new IntersectionObserver(
      async (entries) => {
        if (!entries.some((entry) => entry.isIntersecting)) return;
        observer.disconnect();
        try {
          const response = await fetch(src, {
            signal: abort.signal,
            headers: { 'X-Requested-With': 'Astrion-Video-Cover-1', Range: 'bytes=0-0' }
          });
          if (!response.ok || !response.headers.get('content-type')?.includes('application/json'))
            return;
          const data = await response.json();
          if (abort.signal.aborted || !data.jpeg) return;
          seconds.value = data.seconds;
          poster.value = `data:image/jpeg;base64,${data.jpeg}`;
          emit('loaded');
        } catch {
          // The original remains playable if thumbnail extraction is unavailable.
        }
      },
      { rootMargin: '240px' }
    );
    observer.observe(element);
    cleanup(() => {
      observer.disconnect();
      abort.abort();
    });
  },
  { flush: 'post' }
);
</script>

<template>
  <button
    ref="tile"
    type="button"
    class="video-tile"
    :aria-label="$t('common.playVideo')"
    @click.stop="play"
  >
    <img v-if="poster" :src="poster" alt="" />
    <span class="video-play"><UiIcon name="play" /></span>
    <span v-if="seconds" class="video-duration">{{ duration }}</span>
  </button>
  <Teleport to="body">
    <dialog
      ref="dialog"
      class="video-viewer"
      :aria-label="$t('common.playVideo')"
      @cancel.prevent="close"
      @click.self="close"
    >
      <video
        v-show="!broken"
        ref="player"
        controls
        playsinline
        :poster="poster"
        @error="broken = true"
      />
      <span v-if="broken">{{ $t('common.videoUnavailable') }}</span>
      <button type="button" :aria-label="$t('common.close')" @click="close">
        <UiIcon name="x" />
      </button>
    </dialog>
  </Teleport>
</template>

<style scoped>
.video-tile {
  position: relative;
  display: grid;
  place-items: center;
  width: 100%;
  height: 100%;
  padding: 0;
  overflow: hidden;
  border: 0;
  border-radius: inherit;
  background: var(--surface-soft);
  color: var(--on-accent);
  cursor: pointer;
}
.video-tile > img {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.video-play,
.video-duration {
  display: grid;
  place-items: center;
  position: absolute;
  background: var(--overlay-scrim);
}
.video-play {
  width: 25px;
  height: 25px;
  border-radius: 50%;
}
.video-play .ui-icon {
  transform: translateX(1px);
}
.video-duration {
  right: 2px;
  bottom: 2px;
  height: 14px;
  padding: 0 3px;
  border-radius: 4px;
  font-size: 10px;
  font-variant-numeric: tabular-nums;
}
.video-viewer {
  position: fixed;
  max-width: 95vw;
  max-height: 94vh;
  margin: auto;
  padding: 42px 12px 12px;
  background: var(--surface-base);
  color: var(--text-primary);
  border: 0;
  border-radius: 14px;
}
.video-viewer::backdrop {
  background: var(--overlay-scrim);
}
.video-viewer video {
  display: block;
  max-width: 88vw;
  max-height: 78vh;
}
.video-viewer button {
  position: absolute;
  top: 5px;
  right: 7px;
  display: grid;
  place-items: center;
  width: 32px;
  height: 32px;
  border-radius: 50%;
  border: 0;
  background: var(--surface-soft);
  color: inherit;
  cursor: pointer;
}
</style>
