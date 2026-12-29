<template>
  <UiDialog
    :open="open"
    :title="$t('common.versioning')"
    size="xl"
    :busy="restoring"
    @close="$emit('close')"
  >
    <div class="versioning-controls">
      <div class="ui-dialog-field">
        <span class="ui-dialog-label">{{ $t('overlay.versioningActorLabel') }}</span>
        <UiSelect
          :model-value="actorId"
          :options="actorOptions"
          :label="$t('overlay.versioningActorLabel')"
          :placeholder="$t('overlay.versioningActorPlaceholder')"
          :disabled="!hasConversation || loading || restoring || !actors.length"
          @update:model-value="$emit('select-actor', $event)"
        />
      </div>
      <div v-if="hasConversation && actorId === 'main'" class="ui-dialog-field">
        <span class="ui-dialog-label">{{ $t('overlay.restoreModeLabel') }}</span>
        <UiSelect
          :model-value="restoreMode"
          :options="modeOptions"
          :label="$t('overlay.restoreModeLabel')"
          :disabled="restoring || restoreAvailable === null"
          @update:model-value="$emit('update:restore-mode', $event)"
        />
      </div>
      <div v-if="hasConversation && actorId" class="ui-dialog-field">
        <span class="ui-dialog-label">{{ $t('overlay.restoreScope') }}</span>
        <UiSelect
          :model-value="trackingMode"
          :options="scopeOptions"
          :label="$t('overlay.restoreScope')"
          :disabled="restoring || restoreAvailable === null"
          @update:model-value="$emit('update:tracking-mode', $event)"
        />
      </div>
      <div class="ui-dialog-switch-row">
        <span>{{ $t('overlay.versioningEnabledLabel') }}</span>
        <UiSwitch
          :checked="enabled"
          :label="$t('overlay.versioningEnabledLabel')"
          :disabled="loading || restoring"
          @toggle="$emit('toggle-enabled', !enabled)"
        />
      </div>
      <p v-if="enabled && restoreAvailable === false" class="ui-dialog-note" role="status">
        {{ $t('overlay.versioningWaitForIdle') }}
      </p>
    </div>

    <div v-if="hasConversation && actorId" class="versioning-body">
      <aside class="checkpoint-list scroll-area">
        <div v-if="(loading || listLoading) && !items.length" class="empty">
          {{ $t('overlay.versioningLoadingCheckpoints') }}
        </div>
        <div v-else-if="!items.length" class="empty">{{ $t('overlay.noCheckpoints') }}</div>
        <button
          v-for="item in orderedItems"
          :key="item.seq"
          type="button"
          class="checkpoint-item"
          :class="{ active: selectedSeq === Number(item.seq) }"
          :aria-pressed="selectedSeq === Number(item.seq)"
          :disabled="loading || restoring"
          @click="$emit('select', item.seq)"
        >
          <div class="checkpoint-meta">
            <span class="seq">{{ item.seq }}</span>
            <time v-if="item.timestamp" :datetime="item.timestamp">{{
              formatTime(item.timestamp)
            }}</time>
          </div>
          <div class="preview">{{ item.message_preview || $t('overlay.emptyMessage') }}</div>
          <div class="stats">
            <span class="plus">+{{ item.insertions || 0 }}</span>
            <span class="minus">-{{ item.deletions || 0 }}</span>
            <span>{{ $t('overlay.filesCount', { n: item.files_changed || 0 }) }}</span>
          </div>
        </button>
      </aside>

      <section class="checkpoint-detail scroll-area">
        <div v-if="detailLoading" class="empty">{{ $t('overlay.loadingDetail') }}</div>
        <template v-else-if="detail">
          <div class="checkpoint-detail-header">
            <h3>{{ $t('overlay.detailTitle', { seq: detail.seq }) }}</h3>
            <div class="stats">
              <span class="plus">+{{ detail.insertions || 0 }}</span>
              <span class="minus">-{{ detail.deletions || 0 }}</span>
              <span>{{ $t('overlay.filesCount', { n: detail.files_changed || 0 }) }}</span>
            </div>
          </div>
          <template v-for="(file, idx) in detail.files || []" :key="idx">
            <button
              type="button"
              class="file-row"
              :class="{ 'has-worktree': file.worktree_root }"
              :aria-expanded="expandedFile === idx"
              @click="expandedFile = expandedFile === idx ? null : idx"
            >
              <span class="diff-status">{{ statusLabel(file.status) }}</span>
              <span class="checkpoint-file-location">
                <UiFileName class="file-path" :name="file.path" />
                <span v-if="file.worktree_root" class="file-root">{{ file.worktree_root }}</span>
              </span>
              <span class="stats">
                <span class="plus">+{{ file.insertions || 0 }}</span>
                <span class="minus">-{{ file.deletions || 0 }}</span>
              </span>
            </button>
            <div v-if="expandedFile === idx" class="tool-result-diff scroll-area versioning-diff">
              <div v-if="!(file.patch_lines || []).length" class="empty">
                {{ $t('overlay.noDiffLines') }}
              </div>
              <template v-for="(line, lineIdx) in file.patch_lines || []" :key="lineIdx">
                <div
                  v-for="(subLine, subIdx) in String(line.content ?? '').split('\n')"
                  :key="subIdx"
                  class="diff-line"
                  :class="
                    line.type === 'add' ? 'diff-add' : line.type === 'remove' ? 'diff-remove' : ''
                  "
                >
                  <span class="diff-marker">{{
                    line.type === 'add' ? '+' : line.type === 'remove' ? '-' : ' '
                  }}</span>
                  <span>{{ subLine }}</span>
                </div>
              </template>
              <div v-if="file.patch_truncated" class="ui-dialog-note">
                {{ $t('overlay.diffTruncated') }}
              </div>
            </div>
          </template>
        </template>
        <div v-else-if="items.length" class="empty">{{ $t('overlay.selectCheckpoint') }}</div>
      </section>
    </div>

    <template #actions>
      <UiDialogButton
        :disabled="!hasConversation || loading || restoring"
        @click="$emit('refresh')"
      >
        {{ $t('overlay.refresh') }}
      </UiDialogButton>
      <UiDialogButton
        variant="primary"
        :disabled="
          !enabled || restoreAvailable !== true || !actorId || !detail || loading || restoring
        "
        @click="$emit('confirm')"
      >
        {{ restoring ? $t('overlay.restoring') : $t('overlay.confirmRestore') }}
      </UiDialogButton>
    </template>
  </UiDialog>

  <UiDialog
    :open="!!result"
    :title="$t('overlay.versioningRestoreResult')"
    size="wide"
    @close="$emit('close-result')"
  >
    <template v-if="result">
      <p :class="result.error ? 'ui-dialog-error' : 'ui-dialog-text'">{{ result.message }}</p>
      <div v-if="result.reportPath" class="ui-dialog-field">
        <span class="ui-dialog-label">{{ $t('overlay.versioningReportPath') }}</span>
        <code class="ui-dialog-code report-path">{{ result.reportPath }}</code>
      </div>
      <ul v-if="result.files.length" class="restore-file-list">
        <li v-for="(file, index) in result.files" :key="index" class="restore-file">
          <span
            class="restore-file-status"
            :class="{ 'file-problem': file.status === 'conflict' || file.status === 'failed' }"
          >
            {{ restoreStatusLabel(file.status) }}
          </span>
          <code>{{ file.path }}</code>
          <span v-if="file.root" class="restore-file-note">{{
            $t('overlay.versioningFileRoot', { root: file.root })
          }}</span>
          <span v-if="file.reason" class="restore-file-note">{{ file.reason }}</span>
        </li>
      </ul>
    </template>
    <template #actions>
      <UiDialogButton @click="$emit('close-result')">{{ $t('common.close') }}</UiDialogButton>
    </template>
  </UiDialog>
</template>

<script setup lang="ts">
import UiFileName from '@/components/ui/UiFileName.vue';
import { computed, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import UiDialog from '@/components/ui/UiDialog.vue';
import UiDialogButton from '@/components/ui/UiDialogButton.vue';
import UiSelect from '@/components/ui/UiSelect.vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';
import type { VersioningActor, VersioningRestoreResult } from '@/app/methods/versioning';

type Checkpoint = {
  seq: number | string;
  timestamp?: string;
  message_preview?: string;
  insertions?: number;
  deletions?: number;
  files_changed?: number;
};
type CheckpointDetail = Checkpoint & {
  files?: {
    path: string;
    status: string;
    worktree_root?: string | null;
    insertions?: number;
    deletions?: number;
    patch_lines?: { type: string; content?: string }[];
    patch_truncated?: boolean;
  }[];
};

const props = defineProps<{
  open: boolean;
  hasConversation: boolean;
  enabled: boolean;
  loading: boolean;
  listLoading: boolean;
  actors: VersioningActor[];
  actorId: string;
  items: Checkpoint[];
  selectedSeq: number | null;
  detail: CheckpointDetail | null;
  detailLoading: boolean;
  restoring: boolean;
  restoreAvailable: boolean | null;
  result: VersioningRestoreResult | null;
  restoreMode: string;
  trackingMode: string;
}>();

defineEmits([
  'close',
  'close-result',
  'refresh',
  'toggle-enabled',
  'select-actor',
  'select',
  'confirm',
  'update:restore-mode',
  'update:tracking-mode'
]);

const { t, locale } = useI18n();
const actorOptions = computed(() =>
  props.actors.map((actor) => ({
    value: actor.id,
    label: actor.id === 'main' ? t('overlay.versioningMainActor') : actor.name || actor.id,
    description: actor.id !== 'main' && actor.name ? actor.id : undefined
  }))
);
const scopeOptions = computed(() => [
  { value: 'conversation_only', label: t('overlay.scopeConversationOnly') },
  { value: 'workspace_and_conversation', label: t('overlay.scopeWorkspaceAndConversation') }
]);
const modeOptions = computed(() => [
  { value: 'overwrite', label: t('overlay.modeOverwrite') },
  { value: 'copy', label: t('overlay.modeCopy') }
]);
const orderedItems = computed(() => [...props.items].sort((a, b) => Number(a.seq) - Number(b.seq)));
const expandedFile = ref<number | null>(null);
watch(
  () => props.detail,
  () => {
    expandedFile.value = null;
  }
);

function formatTime(value: string) {
  const date = new Date(value);
  return Number.isNaN(date.getTime())
    ? value
    : date.toLocaleString(locale.value, {
        month: '2-digit',
        day: '2-digit',
        hour: '2-digit',
        minute: '2-digit'
      });
}

function statusLabel(status: string) {
  return (status || '').charAt(0).toUpperCase();
}

function restoreStatusLabel(status: string) {
  switch (status) {
    case 'restored':
      return t('overlay.versioningFileRestored');
    case 'unchanged':
      return t('overlay.versioningFileUnchanged');
    case 'conflict':
      return t('overlay.versioningFileConflict');
    case 'failed':
      return t('overlay.versioningFileFailed');
    case 'pending':
      return t('overlay.versioningFilePending');
    default:
      return status;
  }
}
</script>

<style scoped>
.versioning-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: end;
  gap: 12px 20px;
}

.versioning-controls .ui-dialog-switch-row {
  margin-inline-start: auto;
  gap: 8px;
  min-height: 40px;
}

.versioning-controls .ui-dialog-note {
  flex-basis: 100%;
}

.versioning-controls :deep(.ui-select-trigger) {
  height: 40px;
  max-width: 100%;
  border-radius: 10px;
  font-size: 14px;
}

.versioning-body {
  display: grid;
  grid-template-columns: minmax(0, 290px) minmax(0, 1fr);
  gap: 20px;
  height: min(428px, 54dvh);
}

/* 与 UiDialog 内容区同口径：4px 细条 + border-strong 滑块。
   一旦改用 webkit 伪元素，Chromium 就不再走 macOS overlay 滚动条，
   滚动条会实际占位，不再压住右侧的选项内容；gutter 稳定避免出现/消失时抖动 */
.scroll-area {
  overflow: auto;
  overscroll-behavior: contain;
  scrollbar-gutter: stable;
}

.scroll-area::-webkit-scrollbar {
  width: 4px;
  height: 4px;
}

.scroll-area::-webkit-scrollbar-thumb {
  background: var(--border-strong);
  border-radius: 2px;
}

.scroll-area::-webkit-scrollbar-track {
  background: transparent;
}

.checkpoint-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.checkpoint-item,
.file-row {
  width: 100%;
  padding: 0 8px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: var(--text-primary);
  font: inherit;
  font-size: 13px;
  text-align: left;
  cursor: pointer;
}

.checkpoint-item {
  flex: 0 0 68px;
  display: grid;
  align-content: center;
  gap: 4px;
}

.checkpoint-item:hover:not(:disabled),
.file-row:hover,
.file-row[aria-expanded='true'] {
  background: var(--hover-bg);
}

.checkpoint-item.active {
  background: var(--tab-active);
}

.checkpoint-item:disabled {
  cursor: default;
}

.checkpoint-item:focus-visible,
.file-row:focus-visible {
  outline: 2px solid var(--text-secondary);
  outline-offset: -2px;
}

.checkpoint-meta,
.stats {
  display: flex;
  gap: 8px;
}

.checkpoint-meta {
  justify-content: space-between;
}

.checkpoint-meta,
.stats,
.empty,
.diff-status {
  color: var(--text-secondary);
  font-size: 12px;
}

.seq {
  color: var(--text-primary);
  font-weight: 600;
}

.preview,
.file-path,
.file-root {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.plus {
  color: var(--diff-add-fg);
}

.minus {
  color: var(--diff-del-fg);
}

.file-problem {
  color: var(--state-danger);
}

.checkpoint-detail-header {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 4px 12px;
  margin-bottom: 8px;
}

.checkpoint-detail-header h3 {
  margin: 0;
  font-size: 14px;
  font-weight: 600;
}

.file-row {
  display: grid;
  grid-template-columns: 2ch minmax(0, 1fr) auto;
  align-items: center;
  height: 32px;
  gap: 8px;
}

.file-row.has-worktree {
  height: 44px;
}

.checkpoint-file-location {
  display: flex;
  flex-direction: column;
  overflow-wrap: anywhere;
}

.file-root {
  color: var(--text-secondary);
  font-size: 12px;
}

.versioning-diff {
  max-height: 12em;
  margin: 4px 0;
  padding: 8px;
  background: var(--surface-soft);
  font-family: ui-monospace, monospace;
  font-size: 12px;
  line-height: 1.5;
}

.diff-line {
  display: grid;
  grid-template-columns: 1.5ch minmax(0, 1fr);
  gap: 6px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.diff-marker {
  user-select: none;
}

.diff-remove {
  background: var(--diff-del-bg);
  color: var(--diff-del-fg);
}

.diff-add {
  background: var(--diff-add-bg);
  color: var(--diff-add-fg);
}

.report-path,
.restore-file {
  overflow-wrap: anywhere;
}

.restore-file-list {
  display: grid;
  gap: 12px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.restore-file {
  display: grid;
  grid-template-columns: minmax(80px, max-content) minmax(0, 1fr);
  gap: 2px 12px;
  font-size: 13px;
}

.restore-file-status {
  font-weight: 500;
}

.restore-file-note {
  grid-column: 2;
  color: var(--text-secondary);
  font-size: 12px;
}

@media (max-width: 700px) {
  .versioning-body {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }
}
</style>
