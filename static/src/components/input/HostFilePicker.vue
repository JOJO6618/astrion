<script setup lang="ts">
import UiErrorIndicator from '@/components/ui/UiErrorIndicator.vue';
import UiFileName from '@/components/ui/UiFileName.vue';
import { onBeforeUnmount, ref, watch } from 'vue';
import UiDialog from '@/components/ui/UiDialog.vue';
import UiDialogButton from '@/components/ui/UiDialogButton.vue';
import UiIcon from '@/components/ui/UiIcon.vue';
import { t } from '@/locales';

interface Entry {
  name: string;
  path: string;
  directory: boolean;
}

const props = defineProps<{
  open: boolean;
  workspaceId: string;
  attached: string[];
}>();
const emit = defineEmits<{ close: []; select: [paths: string[]] }>();
const directory = ref('');
const directoryInput = ref('');
const parent = ref<string | null>(null);
const entries = ref<Entry[]>([]);
const selected = ref<string[]>([]);
const loading = ref(false);
const error = ref('');
let request: AbortController | undefined;

async function browse(path?: string) {
  request?.abort();
  const owner = new AbortController();
  request = owner;
  loading.value = true;
  error.value = '';
  try {
    const query = path ? `?directory=${encodeURIComponent(path)}` : '';
    const response = await fetch(`/api/host/file-attachments${query}`, {
      headers: { 'X-Astrion-Workspace-Id': props.workspaceId },
      signal: owner.signal
    });
    const data = await response.json();
    if (!response.ok || !data.success)
      throw new Error(data.error || t('appUi.hostFileBrowseFailed'));
    if (owner.signal.aborted) return;
    directory.value = data.directory;
    directoryInput.value = data.directory;
    parent.value = data.parent;
    entries.value = data.entries;
  } catch (failure) {
    if (!owner.signal.aborted)
      error.value = failure instanceof Error ? failure.message : t('appUi.hostFileBrowseFailed');
  } finally {
    if (request === owner) loading.value = false;
  }
}

function disabled(entry: Entry) {
  if (loading.value) return true;
  if (entry.directory) return false;
  return (
    props.attached.includes(entry.path) ||
    (!selected.value.includes(entry.path) && props.attached.length + selected.value.length >= 9)
  );
}

function toggle(path: string) {
  if (selected.value.includes(path)) {
    selected.value = selected.value.filter((entry) => entry !== path);
  } else if (props.attached.length + selected.value.length < 9) {
    selected.value = [...selected.value, path];
  }
}

watch(
  () => [props.open, props.workspaceId],
  () => {
    request?.abort();
    selected.value = [];
    entries.value = [];
    directory.value = '';
    directoryInput.value = '';
    parent.value = null;
    error.value = '';
    if (props.open && props.workspaceId) void browse();
  },
  { immediate: true }
);
onBeforeUnmount(() => request?.abort());
</script>

<template>
  <UiDialog :open="open" :title="$t('appUi.hostFilePickerTitle')" @close="emit('close')">
    <form
      class="host-file-picker__navigation"
      @submit.prevent="directoryInput && !loading && browse(directoryInput)"
    >
      <button
        type="button"
        class="host-file-picker__up"
        :disabled="!parent || loading"
        :aria-label="$t('appUi.hostFileParent')"
        @click="parent && browse(parent)"
      >
        <UiIcon name="arrow-left" />
      </button>
      <input
        v-model="directoryInput"
        type="text"
        class="ui-dialog-input"
        :aria-label="$t('appUi.hostFileDirectory')"
        :placeholder="$t('appUi.hostFileDirectory')"
        :disabled="loading"
        spellcheck="false"
      />
      <UiDialogButton
        type="submit"
        :disabled="!directoryInput || directoryInput === directory || loading"
      >
        {{ $t('appUi.hostFileGo') }}
      </UiDialogButton>
    </form>
    <p v-if="!loading && !entries.length && !error" class="host-file-picker__empty">
      {{ $t('appUi.hostFileEmpty') }}
    </p>
    <div class="host-file-picker__list" :aria-busy="loading">
      <button
        v-for="entry in entries"
        :key="entry.path"
        type="button"
        class="host-file-picker__row"
        :aria-pressed="
          entry.directory
            ? undefined
            : selected.includes(entry.path) || attached.includes(entry.path)
        "
        :disabled="disabled(entry)"
        @click="entry.directory ? browse(entry.path) : toggle(entry.path)"
      >
        <UiIcon :name="entry.directory ? 'folder-open' : 'file'" />
        <span v-if="entry.directory">{{ entry.name }}</span>
        <UiFileName v-else :name="entry.name" />
      </button>
    </div>
    <template #status><UiErrorIndicator :message="error" /></template>
    <template #actions>
      <UiDialogButton
        variant="primary"
        :disabled="!selected.length"
        @click="emit('select', selected)"
      >
        {{ $t('appUi.attachHostFiles', { count: selected.length }) }}
      </UiDialogButton>
    </template>
  </UiDialog>
</template>

<style scoped>
.host-file-picker__navigation {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--text-secondary);
  font-size: 13px;
  margin-bottom: 8px;
}

.host-file-picker__up,
.host-file-picker__row {
  display: flex;
  align-items: center;
  height: 32px;
  color: var(--text-primary);
  background: transparent;
  border: 0;
  border-radius: 8px;
  cursor: pointer;
}

.host-file-picker__up {
  justify-content: center;
  width: 32px;
  flex: none;
}

.host-file-picker__row {
  width: 100%;
  padding: 0 8px;
  gap: 8px;
  font: inherit;
  text-align: left;
}

.host-file-picker__up:disabled,
.host-file-picker__row:disabled {
  opacity: 0.4;
  cursor: default;
}

.host-file-picker__up:enabled:hover,
.host-file-picker__row:enabled:hover,
.host-file-picker__row[aria-pressed='true'] {
  background: var(--hover-bg);
}

.host-file-picker__row[aria-pressed='true'] {
  color: var(--accent);
}

.host-file-picker__directory,
.host-file-picker__row > span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.host-file-picker__list {
  min-height: 32px;
  font-size: 13px;
}

.host-file-picker__error {
  color: var(--state-danger);
}

.host-file-picker__empty {
  color: var(--text-secondary);
}
</style>
