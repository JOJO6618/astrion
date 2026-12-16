<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue';
const props = defineProps<{ level: number }>();
const meter = ref<HTMLCanvasElement>();
const samples: number[] = [];
let observer: ResizeObserver,
  frame = 0,
  previous = 0,
  envelope = 0;
function draw(now: number) {
  frame = requestAnimationFrame(draw);
  if (now - previous < 36) return;
  previous = now;
  const canvas = meter.value!;
  const ctx = canvas.getContext('2d');
  if (!ctx) return;
  const ratio = window.devicePixelRatio || 1;
  const width = canvas.width / ratio,
    mid = canvas.height / (2 * ratio);
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  ctx.clearRect(0, 0, width, mid * 2);
  const amplitude = Math.min(1, Math.max(0, (props.level - 0.035) * 1.8));
  envelope += (amplitude - envelope) * 0.61;
  samples.push(envelope);
  if (samples.length > 340) samples.shift();
  ctx.lineWidth = 2;
  ctx.lineCap = 'round';
  ctx.strokeStyle = getComputedStyle(canvas).color;
  for (let x = width - 2, i = samples.length - 1; x >= 1; x -= 4, i--) {
    const value = samples[i] || 0;
    const half = Math.max(0.06, value * 12);
    ctx.globalAlpha = Math.min(0.94, 0.22 + value * 1.8) * Math.min(1, 0.3 + x / 32);
    ctx.beginPath();
    ctx.moveTo(x, mid - half);
    ctx.lineTo(x, mid + half);
    ctx.stroke();
  }
}
onMounted(() => {
  const canvas = meter.value!;
  observer = new ResizeObserver(([entry]) => {
    canvas.width = Math.round(entry.contentRect.width * window.devicePixelRatio);
    canvas.height = Math.round(entry.contentRect.height * window.devicePixelRatio);
  });
  observer.observe(canvas);
  frame = requestAnimationFrame(draw);
});
onBeforeUnmount(() => {
  cancelAnimationFrame(frame);
  observer.disconnect();
});
</script>
<template><canvas ref="meter" aria-hidden="true" /></template>
<style scoped>
canvas {
  flex: 1;
  min-width: 0;
  width: 0;
  height: 30px;
  color: var(--text-primary);
}
</style>
