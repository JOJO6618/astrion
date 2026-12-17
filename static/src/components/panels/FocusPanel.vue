<template>
  <aside
    class="sidebar right-sidebar"
    :class="{ collapsed }"
    :style="{ width: collapsed ? '0px' : width + 'px' }"
  >
    <div class="sidebar-header">
      <h3 class="icon-label">
        <span class="icon icon-sm" :style="iconStyle('eye')" aria-hidden="true"></span>
        <span>{{ $t('shell.focusFilesCount', { n: focusedCount }) }}</span>
      </h3>
      <CloseButton
        v-if="showCloseButton"
        :label="$t('shell.closeFocusPanel')"
        @click="$emit('close')"
      />
    </div>
    <div class="focused-files" v-if="!collapsed">
      <div v-if="!focusedCount" class="no-files">{{ $t('shell.noFocusFiles') }}</div>
      <div v-else class="file-tabs">
        <div v-for="(file, path) in focusedFileMap" :key="path" class="file-tab">
          <div class="tab-header">
            <UiFileName class="file-name" :name="path.split('/').pop() || path" :full-path="path" />
            <span class="file-size">{{ formatSize(file.size) }}</span>
          </div>
          <div class="file-content">
            <pre><code :class="languageClass(path)">{{ file.content }}</code></pre>
          </div>
        </div>
      </div>
    </div>
  </aside>
</template>

<script setup lang="ts">
import UiFileName from '@/components/ui/UiFileName.vue';
import { computed } from 'vue';
import { storeToRefs } from 'pinia';
import { useFocusStore } from '@/stores/focus';
import CloseButton from '@/components/common/CloseButton.vue';

defineOptions({ name: 'FocusPanel' });

const props = defineProps<{
  collapsed: boolean;
  width: number;
  iconStyle: (key: string) => Record<string, string>;
  getLanguageClass: (path: string) => string;
  showCloseButton?: boolean;
}>();

defineEmits<{
  (event: 'close'): void;
}>();

const focusStore = useFocusStore();
const { focusedFiles } = storeToRefs(focusStore);
const focusedFileMap = computed(() => focusedFiles.value || {});
const focusedCount = computed(() => Object.keys(focusedFileMap.value).length);

const languageClass = (path: string) => props.getLanguageClass(path);
const formatSize = (size: number) => `${(size / 1024).toFixed(1)}KB`;
const showCloseButton = computed(() => props.showCloseButton === true);
</script>
