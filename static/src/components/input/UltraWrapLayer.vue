<script setup lang="ts">
import { ref, useId } from 'vue';
import type { ReasoningStop } from '@/utils/reasoningStops';

defineProps<{ stop: ReasoningStop; width: number }>();
const svg = ref<SVGSVGElement | null>(null);
const id = useId();
const rainbow = ['red', 'orange', 'yellow', 'green', 'cyan', 'purple', 'pink'];
defineExpose({ svg });
</script>

<template>
  <svg ref="svg" class="ultra-layer" :data-rainbow="stop === 'max'" aria-hidden="true">
    <defs>
      <linearGradient :id="`${id}-rainbow`" gradientUnits="userSpaceOnUse" :x2="width">
        <stop
          v-for="(hue, i) in rainbow"
          :key="hue"
          :offset="i / (rainbow.length - 1)"
          :stop-color="`var(--effort-max-${hue})`"
        />
      </linearGradient>
      <radialGradient :id="`${id}-spot`">
        <stop offset="0" stop-color="white" />
        <stop offset=".3" stop-color="white" stop-opacity=".78" />
        <stop offset=".62" stop-color="white" stop-opacity=".28" />
        <stop offset="1" stop-color="white" stop-opacity="0" />
      </radialGradient>
      <mask
        :id="`${id}-mask`"
        maskUnits="userSpaceOnUse"
        x="-24"
        y="-24"
        :width="width + 48"
        height="80"
      >
        <ellipse v-for="n in 2" :key="n" class="s-spot" :fill="`url(#${id}-spot)`" />
      </mask>
    </defs>
    <rect class="s-body" />
    <path class="s-measure" fill="none" />
    <path class="s-rim" pathLength="100" />
    <path class="s-glint" pathLength="100" :mask="`url(#${id}-mask)`" />
    <path class="s-bridge" />
    <path class="s-tail" />
    <path class="s-tail" />
    <circle class="s-tip" />
    <circle class="s-tip" />
    <circle class="s-anchor" />
    <ellipse class="s-blob" />
  </svg>
</template>

<style scoped>
.ultra-layer {
  color: var(--ultra-color);
  position: absolute;
  left: 0;
  top: -4px;
  width: 100%;
  height: 26px;
  overflow: visible;
  pointer-events: none;
  z-index: 1;
}
.s-rim,
.s-glint {
  fill: none;
  stroke-linecap: round;
  stroke-linejoin: round;
}
</style>
