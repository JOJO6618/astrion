<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import UiDialogButton from '@/components/ui/UiDialogButton.vue';
import conversations from './assets/welcome/conversations.webp';
import browser from './assets/welcome/browser.webp';
import schedule from './assets/welcome/schedule.webp';
import think from './assets/welcome/think.webp';
import sleep from './assets/welcome/sleep.webp';
import settings from './assets/welcome/settings.webp';
import search from './assets/welcome/search.webp';
import vision from './assets/welcome/vision.webp';
import todo from './assets/welcome/todo.webp';
import write from './assets/welcome/write.webp';
import { welcomeCardTransform, welcomeDeckLayout, WELCOME_DECK_EXIT_MS } from './welcomeMotion';

const props = defineProps<{ ready: boolean; busy: boolean; leaving: boolean; error: string }>();
const emit = defineEmits<{ ready: []; enable: []; pose: [state: string] }>();
const features = [
  { state: 'conversations', tint: 'peach', image: conversations, ratio: 300 / 261 },
  { state: 'browser', tint: 'butter', image: browser, ratio: 300 / 214 },
  { state: 'schedule', tint: 'rose', image: schedule, ratio: 273 / 300 },
  { state: 'think', tint: 'lilac', image: think, ratio: 267 / 300 },
  { state: 'sleep', tint: 'sky', image: sleep, ratio: 162 / 300 },
  { state: 'settings', tint: 'mint', image: settings, ratio: 300 / 201 },
  { state: 'search', tint: 'rose', image: search, ratio: 282 / 300 },
  { state: 'vision', tint: 'teal', image: vision, ratio: 300 / 207 },
  { state: 'todo', tint: 'butter', image: todo, ratio: 1 },
  { state: 'write', tint: 'sky', image: write, ratio: 239 / 300 }
];
const page = ref<HTMLElement>();
const copy = ref<HTMLElement>();
const ring = ref<HTMLElement>();
const count = ref(features.length);
const cards = computed(() =>
  Array.from({ length: count.value }, (_, index) => features[index % features.length])
);
const reduced = window.matchMedia('(prefers-reduced-motion: reduce)');
let deck: ReturnType<typeof welcomeDeckLayout> | undefined;
let slots: HTMLElement[] = [];
let spread: number[] = [];
let hovered = -1;
let focused = -1;
let phase = 0;
let speed = 0;
let previousFrame = 0;
let frame = 0;
let layoutVersion = 0;
let disposed = false;
let announced = false;
let observer: ResizeObserver | undefined;
let idleTimer: ReturnType<typeof setTimeout> | undefined;
let exit: { started: number; angles: number[]; visible: boolean[]; travel: number } | undefined;

function previewPose() {
  clearTimeout(idleTimer);
  if (props.busy || props.leaving) return;
  const index = hovered >= 0 ? hovered : focused;
  if (index >= 0) emit('pose', features[index % features.length].state);
  else idleTimer = setTimeout(() => emit('pose', 'idle'), 180);
}

function setHover(index: number) {
  hovered = index;
  previewPose();
}

function setFocus(index: number, event?: FocusEvent) {
  if (event && !(event.currentTarget as HTMLElement).matches(':focus-visible')) return;
  focused = index;
  previewPose();
}

function followPointer(event: PointerEvent) {
  const card = event.currentTarget as HTMLElement;
  const rect = card.getBoundingClientRect();
  card.style.setProperty('--mx', `${((event.clientX - rect.left) / rect.width) * 100}%`);
  card.style.setProperty('--my', `${((event.clientY - rect.top) / rect.height) * 100}%`);
}

function angleAt(index: number, step: number, span: number) {
  const angle = (phase + index * step + span / 2) % span;
  return (angle < 0 ? angle + span : angle) - span / 2;
}

function place(now: number) {
  const layout = deck;
  if (!layout) return;
  const { step, offscreen } = layout;
  const departure = exit;
  if (departure) {
    const progress = Math.min(1, (now - departure.started) / WELCOME_DECK_EXIT_MS);
    const travel = departure.travel * progress ** 3;
    slots.forEach((slot, index) => {
      const angle = departure.angles[index] - travel;
      const visible = progress < 1 && departure.visible[index] && angle > -offscreen - step * 0.3;
      slot.style.visibility = visible ? '' : 'hidden';
      if (visible) slot.style.transform = welcomeCardTransform(layout, angle);
    });
    return;
  }
  const span = slots.length * step;
  const active = hovered >= 0 ? hovered : focused;
  const activeAngle = active >= 0 && !reduced.matches ? angleAt(active, step, span) : null;
  slots.forEach((slot, index) => {
    const angle = angleAt(index, step, span);
    const separation = activeAngle === null ? 0 : (angle - activeAngle) / step;
    const target =
      Math.sign(separation) * step * 0.3 * Math.max(0, 1 - (Math.abs(separation) - 1) * 0.45);
    spread[index] += (target - spread[index]) * 0.16;
    const visible = Math.abs(angle) < offscreen + step * 0.2;
    // Left under right, including when the hovered card lifts.
    slot.style.visibility = visible ? '' : 'hidden';
    if (!visible) return;
    slot.style.zIndex = String(Math.round((angle / step + 50) * 10));
    slot.style.transform = welcomeCardTransform(layout, angle + spread[index]);
  });
}

function tick(now: number) {
  frame = 0;
  if (!deck || disposed) return;
  const dt = previousFrame ? Math.min(0.05, (now - previousFrame) / 1000) : 0;
  previousFrame = now;
  const target =
    props.busy || reduced.matches || hovered >= 0 || focused >= 0 ? 0 : 22 / deck.radius;
  speed += (target - speed) * Math.min(1, dt * 4);
  if (target === 0 && speed < 0.00002) speed = 0;
  phase = (phase - speed * dt) % (slots.length * deck.step);
  place(now);
  if (!exit || now < exit.started + WELCOME_DECK_EXIT_MS) frame = requestAnimationFrame(tick);
}

async function layout() {
  const panel = page.value;
  const hero = copy.value;
  if (!panel?.clientWidth || !hero || !ring.value || props.leaving) return;
  const version = ++layoutVersion;
  deck = welcomeDeckLayout(
    panel.clientWidth,
    panel.clientHeight,
    hero.offsetTop + hero.offsetHeight,
    features.length
  );
  const list = ring.value;
  list.style.setProperty('--card-width', `${deck.width}px`);
  list.style.setProperty('--card-height', `${deck.height}px`);
  list.style.setProperty('--card-text-padding', `${deck.textPadding}px`);
  count.value = deck.count;
  await nextTick();
  if (disposed || version !== layoutVersion || props.leaving) return;
  slots = Array.from(list.children) as HTMLElement[];
  spread = slots.map((_, index) => spread[index] ?? 0);
  place(performance.now());
  if (announced) return;
  // Decode the real card images before the parent reveals the deck, actor and button together.
  await Promise.allSettled(Array.from(list.querySelectorAll('img'), (image) => image.decode()));
  if (disposed || version !== layoutVersion || props.leaving || announced) return;
  announced = true;
  emit('ready');
}

watch(
  () => props.ready,
  (ready) => {
    if (ready && !frame) frame = requestAnimationFrame(tick);
  }
);
watch(
  () => props.busy,
  (busy) => {
    if (busy) clearTimeout(idleTimer);
    else previewPose();
  }
);
watch(
  () => props.leaving,
  (leaving) => {
    if (!leaving || !deck || reduced.matches) return;
    const { step, offscreen } = deck;
    const angles = slots.map(
      (_, index) => angleAt(index, step, slots.length * step) + spread[index]
    );
    const visible = slots.map((slot) => slot.style.visibility !== 'hidden');
    const farthest = Math.max(0, ...angles.filter((_, index) => visible[index]));
    exit = { started: performance.now(), angles, visible, travel: farthest + offscreen + step };
  },
  { flush: 'post' }
);
onMounted(() => {
  if (!page.value || !copy.value) return;
  observer = new ResizeObserver(() => void layout());
  observer.observe(page.value);
  observer.observe(copy.value);
  void layout();
});
onBeforeUnmount(() => {
  disposed = true;
  observer?.disconnect();
  cancelAnimationFrame(frame);
  clearTimeout(idleTimer);
});
</script>

<template>
  <section
    ref="page"
    class="asta-welcome"
    :class="{ 'is-ready': ready, 'is-leaving': leaving }"
    :inert="!ready || leaving"
    :aria-label="$t('asta.title')"
  >
    <div ref="copy" class="asta-welcome-copy">
      <div class="asta-welcome-actor-space" aria-hidden="true"></div>
      <h1>{{ $t('asta.onboarding.heading') }}</h1>
      <p class="asta-welcome-intro">{{ $t('asta.onboarding.intro') }}</p>
      <UiDialogButton
        class="asta-welcome-enable"
        variant="primary"
        :disabled="busy"
        @click="emit('enable')"
        >{{ $t('asta.enable') }}</UiDialogButton
      >
      <p v-if="error" class="asta-welcome-error" role="alert">{{ error }}</p>
    </div>
    <div
      ref="ring"
      class="asta-welcome-ring"
      role="list"
      :aria-label="$t('asta.onboarding.features')"
    >
      <div
        v-for="(feature, index) in cards"
        :key="index"
        class="asta-welcome-slot"
        role="listitem"
        :aria-hidden="index >= features.length || undefined"
      >
        <article
          class="asta-welcome-card"
          :data-tint="feature.tint"
          :tabindex="index < features.length ? 0 : -1"
          @pointerenter="setHover(index)"
          @pointerleave="setHover(-1)"
          @pointermove="followPointer"
          @focus="setFocus(index, $event)"
          @blur="setFocus(-1)"
        >
          <div class="asta-welcome-stage">
            <img
              :src="feature.image"
              :style="{ '--prop-width': `${50 * Math.sqrt(feature.ratio)}%` }"
              alt=""
            />
          </div>
          <div class="asta-welcome-body">
            <span>{{ $t(`asta.onboarding.${feature.state}.tag`) }}</span>
            <h2>{{ $t(`asta.onboarding.${feature.state}.title`) }}</h2>
            <p>{{ $t(`asta.onboarding.${feature.state}.description`) }}</p>
          </div>
        </article>
      </div>
    </div>
  </section>
</template>
