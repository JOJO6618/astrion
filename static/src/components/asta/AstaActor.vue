<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { connectAstaActor } from './actor/client';
import type { ActorFrame } from './actor/protocol';
import apricot from './assets/apricot.png';
import lilac from './assets/lilac.png';
import mint from './assets/mint.png';
import type { AstaAppearance } from '@/stores/asta';

const props = withDefaults(
  defineProps<{ appearance: AstaAppearance; state?: string; portrait?: boolean }>(),
  { state: 'idle', portrait: false }
);
const emit = defineEmits<{ ready: []; poke: [] }>();
const canvas = ref<HTMLCanvasElement>();
const animation = ref<'preparing' | 'animated' | 'static'>('preparing');
const stillUrl = computed(
  () => ({ lilac, mint })[props.appearance.palette as 'lilac' | 'mint'] ?? apricot
);
let disconnect: (() => void) | undefined;
let pointer: ActorFrame['pointer'] = null;
let pokes = 0;
// Indices match the shader material and palette tables.
const materials = ['fabric', 'clay', 'gloss', 'plush'];
const palettes = ['apricot', 'cream', 'lilac', 'mint', 'sky', 'ink'];

function poke(event: MouseEvent | KeyboardEvent) {
  if (props.portrait || (event instanceof KeyboardEvent && event.repeat)) return;
  pokes++;
  emit('poke');
}
function trackPointer(event: PointerEvent) {
  pointer = { x: event.clientX, y: event.clientY, active: true };
}
function clearPointer() {
  pointer = null;
}

function startAnimation() {
  const element = canvas.value;
  if (!element) return;
  disconnect?.();
  animation.value = 'preparing';
  const readFrame = (): ActorFrame => {
    const { left, top, width, height } = element.getBoundingClientRect();
    const scale = Math.min(window.devicePixelRatio || 1, 2);
    return {
      width: Math.max(2, Math.round(element.clientWidth * scale)),
      height: Math.max(2, Math.round(element.clientHeight * scale)),
      rect: { left, top, width, height },
      pointer,
      state: props.state,
      poke: pokes,
      portrait: props.portrait,
      appearance: {
        material: Math.max(0, materials.indexOf(props.appearance.material)),
        palette: Math.max(0, palettes.indexOf(props.appearance.palette)),
        blush: props.appearance.blush,
        seam: props.appearance.seams
      }
    };
  };
  disconnect = connectAstaActor(
    element,
    readFrame,
    () => {
      animation.value = 'animated';
    },
    () => {
      animation.value = 'static';
    },
    props.portrait
  );
  if (!disconnect) animation.value = 'static';
}

onMounted(() => {
  if (!props.portrait) {
    window.addEventListener('pointermove', trackPointer);
    document.addEventListener('pointerleave', clearPointer);
  }
  startAnimation();
  emit('ready');
});
watch(
  () => props.appearance,
  () => {
    if (props.portrait) startAnimation();
  },
  { deep: true }
);
onBeforeUnmount(() => {
  disconnect?.();
  window.removeEventListener('pointermove', trackPointer);
  document.removeEventListener('pointerleave', clearPointer);
});
</script>

<template>
  <span
    class="asta-actor-frame"
    :class="{ 'asta-portrait': portrait }"
    :data-asta-animation="animation"
  >
    <span
      class="asta-actor-image"
      :role="portrait ? undefined : 'img'"
      :aria-label="portrait ? undefined : $t('asta.avatar')"
      :tabindex="portrait ? undefined : 0"
      @click="poke"
      @keydown.enter="poke"
      @keydown.space.prevent="poke"
    >
      <img
        v-if="animation !== 'animated'"
        class="asta-actor asta-actor-still"
        :src="stillUrl"
        alt=""
      />
      <canvas
        ref="canvas"
        class="asta-actor"
        :class="{ 'asta-actor-pending': animation !== 'animated' }"
        aria-hidden="true"
      />
    </span>
    <span
      v-if="!portrait && animation === 'preparing'"
      class="asta-animation-status"
      role="status"
      >{{ $t('asta.preparingAnimation') }}</span
    >
  </span>
</template>

<style scoped>
.asta-actor-frame {
  position: relative;
  display: block;
  width: var(--asta-actor-width, 156px);
  height: var(--asta-actor-height, 100.1px);
}
.asta-actor-image {
  position: absolute;
  inset: 0;
  outline-offset: 3px;
}
.asta-actor {
  position: absolute;
  inset: 0;
  display: block;
  width: 100%;
  height: 100%;
}
.asta-actor-pending {
  visibility: hidden;
}
.asta-actor-still {
  object-fit: contain;
}
.asta-animation-status {
  position: absolute;
  bottom: 0;
  left: 50%;
  width: max-content;
  max-width: 100%;
  height: 18px;
  overflow: hidden;
  transform: translateX(-50%);
  color: var(--text-secondary);
  font-size: 12px;
  line-height: 18px;
  text-align: center;
  white-space: nowrap;
  text-overflow: ellipsis;
  pointer-events: none;
}
@media (max-width: 600px) {
  .asta-actor-frame {
    width: var(--asta-actor-width, 127.4px);
    height: var(--asta-actor-height, 94.9px);
  }
}
.asta-portrait {
  width: 48px;
  height: 48px;
  flex: none;
}
</style>
