<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { portraitFor } from './portrait';
import { createActor } from './actor/renderer';
import type { AstaAppearance } from '@/stores/asta';
const props = withDefaults(defineProps<{ appearance: AstaAppearance; state?: string; portrait?: boolean }>(), { state: 'idle', portrait: false });
const canvas = ref<HTMLCanvasElement>();
const portraitUrl = ref('');
let actor: ReturnType<typeof createActor>;
let mounted = false;
const materials = ['plush', 'clay', 'gloss'];
const palettes = ['apricot', 'cream', 'lilac', 'mint', 'sky', 'ink'];
function update() {
  if (!mounted) return;
  if (props.portrait) { portraitUrl.value = portraitFor(props.appearance); return; }
  if (!canvas.value) return;
  actor?.appearance({ material: materials.indexOf(props.appearance.material), palette: palettes.indexOf(props.appearance.palette), blush: props.appearance.blush, seam: props.appearance.seams });
  actor?.state(props.state);

}
onMounted(() => { mounted = true; if (canvas.value && !props.portrait) actor = createActor(canvas.value); update(); });
watch(() => [props.appearance, props.state], update, { deep: true });
onBeforeUnmount(() => { mounted = false; actor?.dispose(); });
</script>
<template>
  <span v-if="portrait" class="asta-portrait"><img v-if="portraitUrl" :src="portraitUrl" alt="" /></span>
  <canvas v-else ref="canvas" class="asta-actor" role="img" :aria-label="$t('asta.avatar')" tabindex="0" @click="actor?.poke()" @keydown.enter="actor?.poke()" @keydown.space.prevent="actor?.poke()" />
</template>
<style scoped>
.asta-actor { display:block; width:var(--asta-actor-width,156px); height:var(--asta-actor-height,100.1px); outline-offset:3px; }
.asta-portrait { position:relative; display:block; width:48px; height:48px; flex:none; }
.asta-portrait img,.asta-portrait-source { display:block; width:48px; height:48px; object-fit:contain; }
.asta-portrait-source { position:absolute; visibility:hidden; pointer-events:none; }
@media(max-width:600px) { .asta-actor { width:var(--asta-actor-width,127.4px); height:var(--asta-actor-height,94.9px); } }
</style>
