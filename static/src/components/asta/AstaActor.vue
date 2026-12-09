<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { portraitFor } from './portrait';
import { createActor } from './actor/renderer';
import apricot from './assets/apricot.png';
import lilac from './assets/lilac.png';
import mint from './assets/mint.png';
import type { AstaAppearance } from '@/stores/asta';
const props = withDefaults(defineProps<{ appearance: AstaAppearance; state?: string; portrait?: boolean }>(), { state: 'idle', portrait: false });
const emit = defineEmits<{ ready: []; poke: [] }>();
const canvas = ref<HTMLCanvasElement>();
const still = ref<HTMLImageElement>();
const showStill = ref(false);
const portraitUrl = ref('');
const stillUrl = computed(() => ({ lilac, mint }[props.appearance.palette as 'lilac' | 'mint'] ?? apricot));
let actor: ReturnType<typeof createActor>;
defineExpose({ paintFrame: () => actor?.paintFrame() });
let mounted = false;
// Index == uMat in the shader: 0 fabric, 1 clay, 2 gloss, 3 plush.
const materials = ['fabric', 'clay', 'gloss', 'plush'];
const palettes = ['apricot', 'cream', 'lilac', 'mint', 'sky', 'ink'];
function poke(event: MouseEvent | KeyboardEvent) {
  actor?.poke();
  if (!(event instanceof KeyboardEvent) || !event.repeat) emit('poke');
}
function update() {
  if (!mounted) return;
  if (props.portrait) { portraitUrl.value = portraitFor(props.appearance); return; }
  if (!canvas.value) return;
  actor?.appearance({ material: materials.indexOf(props.appearance.material), palette: palettes.indexOf(props.appearance.palette), blush: props.appearance.blush, seam: props.appearance.seams });
  actor?.state(props.state);
}
onMounted(async () => {
  mounted = true;
  if (canvas.value) {
    try { actor = createActor(canvas.value); }
    catch (error) { console.warn('[asta] actor renderer unavailable', error); }
    if (!actor) {
      showStill.value = true;
      await nextTick();
      await still.value?.decode().catch(() => {});
    }
  }
  if (!mounted) return;
  update();
  emit('ready');
});
watch(() => [props.appearance, props.state], update, { deep: true });
onBeforeUnmount(() => { mounted = false; actor?.dispose(); });
</script>
<template>
  <span v-if="portrait" class="asta-portrait"><img v-if="portraitUrl" :src="portraitUrl" alt="" /></span>
  <img v-else-if="showStill" ref="still" class="asta-actor asta-actor-still" :src="stillUrl" :alt="$t('asta.avatar')" tabindex="0" @click="poke" @keydown.enter="poke" @keydown.space.prevent="poke" />
  <canvas v-else ref="canvas" class="asta-actor" role="img" :aria-label="$t('asta.avatar')" tabindex="0" @click="poke" @keydown.enter="poke" @keydown.space.prevent="poke" />
</template>
<style scoped>
.asta-actor { display:block; width:var(--asta-actor-width,156px); height:var(--asta-actor-height,100.1px); outline-offset:3px; }
.asta-actor-still { object-fit:contain; }
.asta-portrait { position:relative; display:block; width:48px; height:48px; flex:none; }
.asta-portrait img,.asta-portrait-source { display:block; width:48px; height:48px; object-fit:contain; }
.asta-portrait-source { position:absolute; visibility:hidden; pointer-events:none; }
@media(max-width:600px) { .asta-actor { width:var(--asta-actor-width,127.4px); height:var(--asta-actor-height,94.9px); } }
</style>
