<script setup lang="ts">
import { computed } from 'vue';
import { fileNameParts } from '@/utils/fileNameParts';
import { vOverflowTip } from './overflowTip';

const props = defineProps<{ name: string; context?: string; suffix?: string; fullPath?: string }>();
const parts = computed(() => fileNameParts(props.name || ''));
</script>

<template>
  <span v-overflow-tip="fullPath" class="ui-file-name">
    <span class="ui-file-stem"
      ><span class="ui-file-head">{{ parts.head }}</span
      ><span class="ui-file-tail">{{ parts.tail }}</span></span
    ><span class="ui-file-extension">{{ parts.extension }}</span
    ><span v-if="context || suffix" class="ui-file-context">{{ suffix || ` · ${context}` }}</span>
  </span>
</template>

<style lang="scss">
/* Shared by Vue labels and the file citations rendered inside Markdown. */
.ui-file-name {
  display: flex;
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  align-items: center;
  text-align: start;
}

.ui-file-stem {
  display: flex;
  min-width: 0;
  overflow: hidden;
  justify-content: flex-end;
}

.ui-file-head,
.ui-file-context {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}

.ui-file-tail,
.ui-file-extension {
  flex: none;
}

.ui-file-context {
  max-width: 35%;
  white-space: pre;
}
</style>
