<script setup lang="ts">
import { ref } from 'vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';
import { useComputerStore } from '@/stores/computerUse';

const store = useComputerStore();
const retina = ref(true);
const sizes = [
  [1280, 800],
  [1440, 900],
  [1920, 1080]
];
const mode = ref(2);
const choosing = ref(false);
function toggle() {
  choosing.value = !choosing.value;
}
async function create() {
  const [width, height] = sizes[mode.value];
  await store.act('create', { width, height, scale: retina.value ? 2 : 1 });
  if (!store.error) choosing.value = false;
}
</script>

<template>
  <div class="cu-create">
    <slot :choosing="choosing" :toggle="toggle">
      <button type="button" class="cu-add" :aria-expanded="choosing" @click="toggle">
        {{ choosing ? '−' : '+' }} {{ $t('computer.create') }}
      </button>
    </slot>
    <template v-if="choosing">
      <div class="cu-actions">
        <button
          v-for="(size, i) in sizes"
          :key="i"
          type="button"
          :aria-pressed="mode === i"
          @click="mode = i"
        >
          {{ size.join('×') }}
        </button>
      </div>
      <div class="cu-row">
        <span>HiDPI</span><UiSwitch label="HiDPI" :checked="retina" @toggle="retina = !retina" />
      </div>
      <button class="cu-primary" type="button" :disabled="store.busy" @click="create">
        {{ $t('computer.create') }}
      </button>
    </template>
  </div>
</template>
