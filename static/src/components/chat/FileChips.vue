<template>
  <div class="file-chip-row" role="list">
    <div
      v-for="file in normalizedFiles"
      :key="file.path"
      class="file-chip"
      :class="{
        [`is-${variant}`]: true,
        'is-clickable': canPreview(file),
        'is-previewing': canPreview(file) && quickDock.previewPath === file.path
      }"
      role="listitem"
      :aria-label="file.path"
      :tabindex="canPreview(file) ? 0 : undefined"
      @click="previewFile(file)"
      @keydown.enter.self.prevent="previewFile(file)"
      @keydown.space.self.prevent="previewFile(file)"
    >
      <span class="file-chip-icon" :style="{ color: `var(--file-kind-${file.kind})` }">
        <svg
          width="32"
          height="32"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="1.6"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
        >
          <path class="file-chip-page" :d="FILE_BODY_PATH" />
          <path d="M14 2v5a1 1 0 0 0 1 1h5" />
          <template v-if="file.kind === 'word'">
            <path d="M9 13h6" />
            <path d="M9 16.5h6" />
          </template>
          <template v-else-if="file.kind === 'excel'">
            <path d="M9 12h6v5H9z" />
            <path d="M9 14.5h6" />
            <path d="M12 12v5" />
          </template>
          <template v-else-if="file.kind === 'ppt'">
            <path d="M9.5 17v-3.5" />
            <path d="M12.5 17V12" />
            <path d="M15.5 17v-2" />
          </template>
          <template v-else-if="file.kind === 'pdf'">
            <path d="M12 11.5v6" />
            <path d="m9.5 15 2.5 2.5 2.5-2.5" />
          </template>
          <template v-else-if="file.kind === 'text'">
            <path d="M9 13h6" />
            <path d="M9 16.5h4" />
          </template>
          <template v-else-if="file.kind === 'code'">
            <path d="m10 12.5-2 2 2 2" />
            <path d="m14 12.5 2 2-2 2" />
          </template>
          <template v-else-if="file.kind === 'archive'">
            <path d="M9 12.5h6v4.5H9z" />
            <path d="M11 12.5V11h2v1.5" />
          </template>
        </svg>
      </span>
      <span class="file-chip-meta">
        <UiFileName class="file-chip-name" :name="file.name" />
        <span class="file-chip-type">{{ $t(file.labelKey) }}</span>
      </span>
      <button
        v-if="removable"
        type="button"
        class="file-chip-remove"
        :aria-label="$t('chat.removeFile', { name: file.name })"
        @click.stop="$emit('remove', file.path)"
      >
        <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true">
          <path
            d="M2.5 2.5l5 5M7.5 2.5l-5 5"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-linecap="round"
          />
        </svg>
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import UiFileName from '@/components/ui/UiFileName.vue';
import { useQuickDockStore } from '@/stores/quickDock';
import { useUiStore } from '@/stores/ui';
import { isHostFileAttachment } from '@/utils/hostFileAttachments';

interface FileChipEntry {
  path: string;
  name: string;
  kind: string;
  labelKey: string;
}

const FILE_BODY_PATH =
  'M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z';

// 类型识别表：扩展名 → { 类型键（对应 --file-kind-* token / 图标笔画）, 类型标签 key（模板 $t 解析） }
// 注意：labelKey 存文案 key（模块顶层禁止调 t()），模板里 $t(file.labelKey) 渲染时求值。
const FILE_KIND_MAP: Record<string, { kind: string; labelKey: string }> = {
  doc: { kind: 'word', labelKey: 'chat.fileTypeDoc' },
  docx: { kind: 'word', labelKey: 'chat.fileTypeDoc' },
  xls: { kind: 'excel', labelKey: 'chat.fileTypeSheet' },
  xlsx: { kind: 'excel', labelKey: 'chat.fileTypeSheet' },
  csv: { kind: 'excel', labelKey: 'chat.fileTypeSheet' },
  ppt: { kind: 'ppt', labelKey: 'chat.fileTypeSlides' },
  pptx: { kind: 'ppt', labelKey: 'chat.fileTypeSlides' },
  pdf: { kind: 'pdf', labelKey: 'chat.fileTypePdf' },
  txt: { kind: 'text', labelKey: 'chat.fileTypeText' },
  md: { kind: 'text', labelKey: 'chat.fileTypeText' },
  log: { kind: 'text', labelKey: 'chat.fileTypeText' },
  zip: { kind: 'archive', labelKey: 'chat.fileTypeArchive' },
  tar: { kind: 'archive', labelKey: 'chat.fileTypeArchive' },
  gz: { kind: 'archive', labelKey: 'chat.fileTypeArchive' },
  tgz: { kind: 'archive', labelKey: 'chat.fileTypeArchive' },
  bz2: { kind: 'archive', labelKey: 'chat.fileTypeArchive' },
  xz: { kind: 'archive', labelKey: 'chat.fileTypeArchive' },
  '7z': { kind: 'archive', labelKey: 'chat.fileTypeArchive' },
  rar: { kind: 'archive', labelKey: 'chat.fileTypeArchive' }
};

const CODE_EXTENSIONS = new Set([
  'js',
  'mjs',
  'cjs',
  'ts',
  'jsx',
  'tsx',
  'vue',
  'py',
  'java',
  'c',
  'h',
  'cpp',
  'cc',
  'hpp',
  'go',
  'rs',
  'rb',
  'php',
  'html',
  'htm',
  'css',
  'scss',
  'less',
  'json',
  'xml',
  'yml',
  'yaml',
  'toml',
  'ini',
  'cfg',
  'sh',
  'bash',
  'zsh',
  'sql',
  'swift',
  'kt',
  'kts',
  'lua',
  'r',
  'dart'
]);

const props = withDefaults(
  defineProps<{
    files?: Array<string | { path?: string; name?: string }>;
    removable?: boolean;
    previewable?: boolean;
    openFile?: (path: string) => void;
    // card：消息里的附件卡（细边框）；composer：输入栏内（无边框，底色比输入壳深一级）；
    // bubble：与所在气泡同源（无边框、气泡圆角，底色取父级 --file-chip-bubble-bg）
    variant?: 'card' | 'composer' | 'bubble';
  }>(),
  { files: () => [], removable: false, previewable: true, variant: 'card' }
);

defineEmits<{ (e: 'remove', path: string): void }>();

const basename = (path: string): string => {
  const parts = String(path || '')
    .split(/[/\\]/)
    .filter(Boolean);
  return parts.length ? parts[parts.length - 1] : String(path || '');
};

const resolveKind = (name: string): { kind: string; labelKey: string } => {
  const ext = (name.includes('.') ? name.split('.').pop() || '' : '').trim().toLowerCase();
  if (ext && FILE_KIND_MAP[ext]) {
    return FILE_KIND_MAP[ext];
  }
  if (ext && CODE_EXTENSIONS.has(ext)) {
    return { kind: 'code', labelKey: 'chat.fileTypeCode' };
  }
  return { kind: 'generic', labelKey: 'chat.fileTypeGeneric' };
};

const normalizedFiles = computed<FileChipEntry[]>(() => {
  return (props.files || [])
    .map((item) => {
      const path = typeof item === 'string' ? item : String(item?.path || '');
      if (!path) return null;
      const name =
        (typeof item === 'object' && item && typeof item.name === 'string' && item.name) ||
        basename(path);
      const { kind, labelKey } = resolveKind(name);
      return { path, name, kind, labelKey };
    })
    .filter((entry): entry is FileChipEntry => !!entry);
});

const quickDock = useQuickDockStore();
const uiStore = useUiStore();

// 预览面板移动端不渲染，移动端点击不生效
const canPreview = (file: FileChipEntry) =>
  props.previewable &&
  (!!props.openFile || (!uiStore.isMobileViewport && !isHostFileAttachment(file.path)));

// 点击文件块 → 快捷窗口文件预览面板显示该文件。
// openPreview 对同路径是 toggle 关闭；文件块点击语义是「查看」，同路径保持打开。
const previewFile = (file: FileChipEntry) => {
  if (!canPreview(file)) return;
  if (props.openFile) {
    props.openFile(file.path);
    return;
  }
  if (quickDock.previewPath === file.path) return;
  quickDock.openPreview(file.path);
};
</script>

<style scoped>
.file-chip-row {
  display: contents;
}

.file-chip {
  position: relative;
  flex: none;
  box-sizing: border-box;
  width: 204px;
  height: 60px;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 14px 0 10px;
  border-radius: 12px;
  transition:
    background-color 0.15s ease,
    border-color 0.15s ease,
    filter 0.15s ease;
}

.file-chip.is-clickable {
  cursor: pointer;
}

/* card：消息附件卡，保留细边框作轮廓 */
.file-chip.is-card {
  background: var(--surface-base);
  border: 1px solid var(--border-default);
}

/* 深色：--surface-base(#1a1a1a) 比周围更暗会沉成一坨近黑，以 --chip-bg 为基色提亮一级 */
body[data-theme='dark'] .file-chip.is-card {
  background: color-mix(in srgb, var(--chip-bg) 88%, white);
  border-color: var(--border-strong);
}

.file-chip.is-card.is-clickable:hover,
.file-chip.is-card.is-previewing {
  border-color: var(--border-strong);
}

/* composer：输入壳内，无边框，靠底色与输入壳区分 */
.file-chip.is-composer {
  background: var(--chip-bg);
}

.file-chip.is-composer.is-clickable:hover,
.file-chip.is-composer.is-previewing {
  background: color-mix(in srgb, var(--chip-bg) 92%, black);
}

body[data-theme='dark'] .file-chip.is-composer {
  background: color-mix(in srgb, var(--chip-bg) 88%, white);
}

body[data-theme='dark'] .file-chip.is-composer.is-clickable:hover,
body[data-theme='dark'] .file-chip.is-composer.is-previewing {
  background: color-mix(in srgb, var(--chip-bg) 82%, white);
}

/* bubble：与气泡同底色、无边框、同圆角；尾角由宿主按消息分组决定 */
.file-chip.is-bubble {
  height: 58px;
  padding: 0 16px 0 12px;
  border-radius: 17px;
  background: var(--file-chip-bubble-bg);
}

.file-chip.is-bubble.is-clickable:hover {
  filter: brightness(0.97);
}

body[data-theme='dark'] .file-chip.is-bubble.is-clickable:hover {
  filter: brightness(1.15);
}

/* 图标不再套色块：svg 直接取文件类型色，页面淡色填充 */
.file-chip-icon {
  flex: none;
  display: flex;
}

.file-chip-icon svg {
  display: block;
}

.file-chip-page {
  fill: color-mix(in srgb, currentColor 12%, transparent);
}

.file-chip-meta {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
  line-height: 1.25;
}

.file-chip-name {
  font-size: calc(13px * var(--conversation-font-scale, 1));
  font-weight: 600;
  color: var(--text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.file-chip-type {
  font-size: calc(11px * var(--conversation-font-scale, 1));
  color: var(--text-secondary);
}

.file-chip-remove {
  position: absolute;
  top: -7px;
  right: -7px;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: var(--surface-base);
  border: 1px solid var(--border-default);
  color: var(--text-secondary);
  display: none;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  padding: 0;
  transition: color 0.15s ease;
}

body[data-theme='dark'] .file-chip-remove {
  background: color-mix(in srgb, var(--chip-bg) 88%, white);
  border-color: var(--border-strong);
}

.file-chip:hover .file-chip-remove {
  display: flex;
}

.file-chip-remove:hover {
  color: var(--state-danger);
}
</style>
