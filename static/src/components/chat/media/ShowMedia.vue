<script setup lang="ts">
import { computed, inject, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useUiStore } from '@/stores/ui';
import { mediaLayout } from '@/utils/mediaLayout';
import { parseMedia, mediaUrl } from './media';
import MediaPlayer from './MediaPlayer.vue';

const props = defineProps<{ source: string; origin?: string }>();
const chat = inject('chatMediaOnly', false);
const group = computed(() => parseMedia(props.source));
const entries = computed(() =>
  Array.isArray(group.value)
    ? group.value.map((item) => ({
        ...item,
        url: mediaUrl(item.src, chat, props.origin),
        poster: mediaUrl(item.poster, chat, props.origin)
      }))
    : []
);
const kind = computed(() => entries.value[0]?.kind);
const multi = computed(() => entries.value.length > 1 && kind.value !== 'audio');
const pages = computed(
  () => multi.value && kind.value === 'image' && mediaLayout.value === 'pages'
);
const rail = ref<HTMLElement>();
const left = ref(false),
  right = ref(false),
  current = ref(0);
const failed = ref(new Set<number>());
let resize: ResizeObserver | undefined;
let drag: { x: number; scroll: number } | undefined;
let moved = false;
function measure() {
  const el = rail.value;
  if (!el) return;
  left.value = el.scrollLeft > 1;
  right.value = el.scrollLeft + el.clientWidth < el.scrollWidth - 1;
  current.value = Math.round(el.scrollLeft / (el.clientWidth + 10));
}
function step(n: number) {
  const el = rail.value;
  if (!el) return;
  el.scrollBy({
    left: n * (pages.value ? el.clientWidth + 10 : el.clientWidth * 0.8),
    behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth'
  });
}
function begin(e: PointerEvent) {
  moved = false;
  if (e.pointerType !== 'mouse' || e.button || !multi.value || kind.value !== 'image') return;
  drag = { x: e.clientX, scroll: rail.value!.scrollLeft };
}
function move(e: PointerEvent) {
  if (!drag || !rail.value || !(e.buttons & 1)) return;
  const delta = drag.x - e.clientX;
  if (!moved && Math.abs(delta) < 5) return;
  moved = true;
  rail.value.setPointerCapture(e.pointerId);
  rail.value.classList.add('dragging');
  rail.value.scrollLeft = drag.scroll + delta;
}
function end() {
  drag = undefined;
  rail.value?.classList.remove('dragging');
}
function preview(index: number, event: MouseEvent) {
  if (moved && event.detail) return;
  const available = entries.value.filter((v, i) => v.url && !failed.value.has(i));
  const item = entries.value[index];
  useUiStore().openImagePreview({
    url: item.url,
    name: item.name,
    gallery: available.map(({ url, name }) => ({ url, name })),
    index: available.indexOf(item)
  });
}
function observe() {
  resize?.disconnect();
  if (rail.value) {
    resize?.observe(rail.value);
    for (const child of rail.value.children) resize?.observe(child);
  }
  measure();
}
onMounted(() => {
  resize = new ResizeObserver(measure);
  observe();
});
onBeforeUnmount(() => resize?.disconnect());
watch([entries, pages], ([items], [old]) => {
  if (items !== old) failed.value = new Set();
  void nextTick(() => {
    if (rail.value) rail.value.scrollLeft = 0;
    observe();
  });
});
</script>
<template>
  <div class="show-media" :class="{ multi, pages }">
    <span v-if="typeof group === 'string'" class="error">{{ $t(`overlay.${group}`) }}</span>
    <div
      v-else
      ref="rail"
      class="rail"
      :class="kind"
      :tabindex="multi ? 0 : undefined"
      @scroll.passive="measure"
      @keydown.left.self.prevent="step(-1)"
      @keydown.right.self.prevent="step(1)"
      @pointerdown="begin"
      @pointermove="move"
      @pointerup="end"
      @pointercancel="end"
      @lostpointercapture="end"
    >
      <figure v-for="(item, i) in entries" :key="`${i}:${item.kind}:${item.url}:${item.poster}`">
        <span v-if="!item.url || failed.has(i)" class="error">{{ $t('overlay.mediaError') }}</span>
        <button
          v-else-if="item.kind === 'image'"
          type="button"
          class="photo"
          @click.stop="preview(i, $event)"
        >
          <img
            :src="item.url"
            :alt="item.name || $t('overlay.imagePreview')"
            draggable="false"
            loading="lazy"
            referrerpolicy="no-referrer"
            @error="failed.add(i)"
            @load="measure"
          />
        </button>
        <MediaPlayer v-else :item="item" />
        <figcaption v-if="item.name && item.kind !== 'audio'">{{ item.name }}</figcaption>
      </figure>
    </div>
    <template v-if="multi">
      <button
        v-if="left"
        class="nav prev"
        type="button"
        :aria-label="$t('overlay.mediaPrevious')"
        @click="step(-1)"
      >
        ‹
      </button>
      <button
        v-if="right"
        class="nav next"
        type="button"
        :aria-label="$t('overlay.mediaNext')"
        @click="step(1)"
      >
        ›
      </button>
      <div v-if="pages" class="count">{{ current + 1 }} / {{ entries.length }}</div>
    </template>
  </div>
</template>
<style scoped>
.show-media {
  position: relative;
  min-width: 0;
  max-width: 100%;
  margin: 14px 0;
  container-type: inline-size;
}
.rail {
  display: flex;
  gap: 10px;
  align-items: center;
  justify-content: safe center;
  overflow-x: auto;
  scrollbar-width: none;
  overscroll-behavior-x: contain;
}
.rail::-webkit-scrollbar {
  display: none;
}
figure {
  margin: 0;
  flex: none;
  min-width: 0;
  max-width: 100%;
  text-align: center;
}
.audio {
  flex-direction: column;
}
.audio figure {
  width: min(100%, 500px);
}
.video figure {
  width: min(100%, 620px);
}
.multi .video figure {
  width: min(92%, 420px);
}
button {
  border: 0;
  padding: 0;
  background: transparent;
  color: inherit;
  cursor: pointer;
}
.photo {
  display: block;
  width: 100%;
  cursor: zoom-in;
}
.show-media .rail .photo img {
  display: block;
  margin: auto;
  border: 0;
  width: auto;
  min-width: 0;
  max-width: 100%;
  max-height: min(72vh, 720px);
  object-fit: contain;
  border-radius: 12px;
  user-select: none;
}
.multi:not(.pages) .rail .photo img {
  height: clamp(150px, 48cqi, 260px);
  max-width: 100cqi;
}
.pages .rail {
  scroll-snap-type: x mandatory;
}
.pages figure {
  flex-basis: 100%;
  scroll-snap-align: center;
}
.pages .photo {
  display: grid;
  place-items: center;
  height: min(85cqi, 60vh, 500px);
}
.pages .rail .photo img {
  max-height: min(85cqi, 60vh, 500px);
}
.rail.dragging {
  scroll-snap-type: none;
  cursor: grabbing;
}
.nav {
  position: absolute;
  top: 50%;
  transform: translateY(-50%);
  width: 34px;
  height: 34px;
  border-radius: 50%;
  color: var(--lightbox-text);
  background: var(--overlay-scrim);
  font-size: 24px;
  line-height: 30px;
}
.prev {
  left: 6px;
}
.next {
  right: 6px;
}
@media (hover: hover) {
  .show-media:not(:hover):not(:focus-within) .nav {
    opacity: 0;
  }
}
@media (hover: none) {
  .nav {
    display: none;
  }
}
figcaption,
.count,
.error {
  margin-top: 6px;
  font-size: 12px;
  color: var(--text-secondary);
  text-align: center;
  overflow-wrap: anywhere;
}
figcaption {
  width: 0;
  min-width: 100%;
}
.error {
  display: block;
  padding: 16px;
}
</style>
