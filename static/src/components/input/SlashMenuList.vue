<script setup lang="ts">
import { ref, type CSSProperties } from 'vue';

defineProps<{
  label: string;
  items: readonly { id: string; label: string; description: string; disabled?: boolean }[];
  empty: string;
  active: number;
  highlight: CSSProperties;
}>();
const emit = defineEmits<{ select: [index: number]; scroll: [] }>();
const list = ref<HTMLElement | null>(null);
defineExpose({ list });
</script>

<template>
  <div class="skill-slash-menu-wrapper" role="listbox" :aria-label="label">
    <div ref="list" class="skill-slash-menu" @scroll="emit('scroll')">
      <button
        v-for="(item, index) in items"
        :key="item.id"
        type="button"
        class="skill-slash-item"
        :class="{
          'skill-slash-item--active': index === active && highlight.display !== 'none',
          'skill-slash-item--disabled': item.disabled
        }"
        role="option"
        :aria-selected="index === active"
        :disabled="item.disabled"
        @mousedown.prevent="emit('select', index)"
        @click.prevent="$event.detail === 0 && emit('select', index)"
      >
        <span class="skill-slash-item__name">{{ item.label }}</span>
        <span class="skill-slash-item__description">{{ item.description }}</span>
      </button>
      <div v-if="!items.length" class="skill-slash-empty">{{ empty }}</div>
    </div>
    <div class="skill-slash-menu__highlight" :style="highlight" />
  </div>
</template>
