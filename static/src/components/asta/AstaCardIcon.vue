<script setup lang="ts">
defineProps<{ kind: 'clock' | 'chat' | 'sliders' | 'check' }>();
</script>
<template>
  <svg
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    :stroke-width="kind === 'check' ? 1.8 : 1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <template v-if="kind === 'clock'">
      <circle cx="12" cy="12" r="8.5" />
      <path d="M12 7.5V12l3 2" />
    </template>
    <path
      v-else-if="kind === 'chat'"
      d="M4.5 7A2.5 2.5 0 0 1 7 4.5h10A2.5 2.5 0 0 1 19.5 7v7a2.5 2.5 0 0 1-2.5 2.5h-6.5L6 19.5v-3H7A2.5 2.5 0 0 1 4.5 14z"
    />
    <template v-else-if="kind === 'sliders'">
      <path d="M4.5 8h8M17.5 8h2M4.5 16h2M11.5 16h8" />
      <circle cx="15" cy="8" r="2.5" />
      <circle cx="9" cy="16" r="2.5" />
    </template>
    <path v-else d="M5.5 12.5l4 4 9-9" />
  </svg>
</template>
