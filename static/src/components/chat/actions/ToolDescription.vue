<script setup lang="ts">
import { computed } from 'vue';
import UiFileName from '@/components/ui/UiFileName.vue';

const props = defineProps<{ tool: Record<string, any>; text: string }>();
// Descriptions can also be commands, search terms or progress updates.
const path = computed(() => {
  if (!props.text) return '';
  const args = props.tool.argumentSnapshot || props.tool.arguments;
  const candidates = [args?.path, args?.file_path, args?.target_path, props.tool.result?.path];
  return candidates.find(
    (value) =>
      typeof value === 'string' &&
      (value === props.text || value.split(/[/\\]/).pop() === props.text)
  );
});
</script>

<template>
  <UiFileName v-if="path" class="tool-desc" :name="text" :full-path="path" />
  <span v-else class="tool-desc">{{ text }}</span>
</template>
