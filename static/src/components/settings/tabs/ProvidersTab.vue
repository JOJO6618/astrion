<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { t } from '@/locales';
import { storeToRefs } from 'pinia';
import { useProvidersStore } from '@/stores/providers';
import type { ProviderCatalogEntry } from '@/stores/providers';
import { useUiStore } from '@/stores/ui';
import { notifyModelCatalogChanged } from '@/composables/useModelCatalogAutoRefresh';
import ProviderIcon from './providers/ProviderIcon.vue';
import UiErrorIndicator from '@/components/ui/UiErrorIndicator.vue';
import UiIconButton from '@/components/ui/UiIconButton.vue';
import UiDialog from '@/components/ui/UiDialog.vue';
import UiMenu from '@/components/ui/UiMenu.vue';
import type { UiMenuItem } from '@/components/ui/UiMenu.vue';
import ConnectDialog from './providers/ConnectDialog.vue';
import CodexConnectDialog from './providers/CodexConnectDialog.vue';
import CustomProviderDialog from './providers/CustomProviderDialog.vue';

defineOptions({ name: 'ProvidersTab' });

/**
 * 设置页「提供商」分区（仅管理员可见，导航层已挡）。
 * 已连接分区 + 目录分区（含自定义提供商入口行），行式列表对齐设计稿：
 * 图标、名称、模型数量与异常标识、行尾操作。
 */

const providersStore = useProvidersStore();
const { loading, loadError, busyMap, connectedEntries, catalogEntries } =
  storeToRefs(providersStore);
const uiStore = useUiStore();

// ── 弹窗状态 ──
const connectTarget = ref<ProviderCatalogEntry | null>(null);
const codexTarget = ref<ProviderCatalogEntry | null>(null);
const customDialogOpen = ref(false);
const details = ref<ProviderCatalogEntry | null>(null);

// ── protocol_note 提示标记（hover/点击显示说明，自定义 tooltip） ──
const noteOpenFor = ref<string>('');

const toggleNote = (id: string) => {
  noteOpenFor.value = noteOpenFor.value === id ? '' : id;
};

const protocolNoteText = (entry: ProviderCatalogEntry): string => {
  if (entry.protocol_note === 'multi_protocol_partial') {
    const base = t('settings.protocolNoteMultiPartial');
    const count = entry.unsupported_protocol_count || 0;
    return count > 0 ? `${base} ${t('settings.protocolNoteMultiPartialCount', { count })}` : base;
  }
  return String(entry.protocol_note || '');
};

// ── 连接入口：按 auth 分发 ──
const openConnect = (entry: ProviderCatalogEntry) => {
  if (entry.auth === 'codex_oauth') {
    codexTarget.value = entry;
    return;
  }
  if (entry.auth === 'none') {
    // 本地无密钥条目（Ollama / LM Studio）：无需弹窗，直接连接
    void connectLocal(entry);
    return;
  }
  connectTarget.value = entry;
};

const connectLocal = async (entry: ProviderCatalogEntry) => {
  const result = await providersStore.connectCatalog(entry);
  if (result.ok) {
    uiStore.pushToast({
      message:
        result.modelsError || t('settings.connectSuccess', { count: result.modelsCount ?? 0 }),
      type: result.modelsError ? 'warning' : 'success'
    });
  } else {
    // 后端错误原样展示（已知语义错误转成人话）
    uiStore.pushToast({ message: errorText(result.error), type: 'error' });
  }
};

/** 后端错误码 → 展示文案（未知错误原样展示） */
const errorText = (error?: string): string => {
  if (error === 'duplicate_connection') return t('settings.providerDuplicateConnection');
  if (error === 'login_in_progress') return t('personalization.codexLoginInProgress');
  return error || t('common.unknownError');
};

/** 目录入口行按钮文案：已有连接时是「添加」（继续添加独立 Key / 账号） */
const addLabel = (entry: ProviderCatalogEntry): string => {
  if (entry.auth === 'codex_oauth') {
    return entry.has_connections ? t('settings.providerAddAccount') : t('settings.providerConnect');
  }
  return entry.has_connections ? t('settings.providerAddKey') : t('settings.providerConnect');
};

// ── 刷新 / 断开 ──
const refresh = async (entry: ProviderCatalogEntry) => {
  if (busyOf.value[entry.id] || isCredentialMissing(entry)) return;
  const result = await providersStore.refreshProvider(entry);
  notifyModelCatalogChanged([
    {
      id: entry.id,
      kind: entry.auth === 'codex_oauth' ? 'codex' : 'provider',
      success: result.ok && !result.modelsError
    }
  ]);
  if (!result.ok && !providersStore.connectedEntries.some((row) => row.id === entry.id)) {
    uiStore.pushToast({ message: errorText(result.error), type: 'error' });
  } else if (result.ok && !result.modelsError) {
    uiStore.pushToast({
      message: t('settings.refreshSuccess', { count: result.modelsCount ?? 0 }),
      type: 'success'
    });
  }
};

const disconnect = async (entry: ProviderCatalogEntry) => {
  const missing = isCredentialMissing(entry);
  // 自定义提供商不在目录中，断开即彻底删除（凭证+模型一并移除），文案区分。
  // 凭证暂缺的订阅账号仍使用 /api/codex/logout 移除登记（复用同一链路）。
  const ok = await uiStore.requestConfirm({
    title: entry.custom
      ? t('settings.deleteProviderConfirmTitle')
      : t('settings.disconnectConfirmTitle'),
    message: entry.custom
      ? t('settings.deleteProviderConfirmMessage', { name: entry.name })
      : t('settings.disconnectConfirmMessage', { name: entry.name }),
    confirmText: entry.custom
      ? t('settings.providerDelete')
      : missing
        ? t('settings.providerRemoveAccount')
        : t('settings.providerDisconnect'),
    confirmVariant: 'danger'
  });
  if (!ok) return;
  const result = await providersStore.disconnectProvider(entry);
  if (!result.ok) {
    uiStore.pushToast({ message: errorText(result.error), type: 'error' });
  }
};

const busyOf = computed(() => busyMap.value);

const isCredentialMissing = (entry: ProviderCatalogEntry): boolean =>
  entry.credential_missing === true ||
  entry.state === 'credential_missing' ||
  entry.connected === false;

const connectedDesc = (entry: ProviderCatalogEntry): string => {
  let status: string;
  if (isCredentialMissing(entry)) status = t('settings.providerCredentialMissing');
  else if (typeof entry.models_count === 'number')
    status = t('settings.providerModelsCount', { count: entry.models_count });
  else status = t('settings.providerConnected');
  return status;
};

// ── 已连接提供商的「⋯」操作菜单（刷新模型 / 断开）：每行右侧只保留一个按钮 ──
const menuEntry = ref<ProviderCatalogEntry | null>(null);
const menuAnchor = ref<HTMLElement | null>(null);

const openMenu = (entry: ProviderCatalogEntry, event: MouseEvent) => {
  if (menuEntry.value?.id === entry.id) {
    menuEntry.value = null;
    return;
  }
  menuAnchor.value = event.currentTarget as HTMLElement;
  menuEntry.value = entry;
};

const closeMenu = (restoreFocus: boolean) => {
  const anchor = menuAnchor.value;
  menuEntry.value = null;
  if (restoreFocus) anchor?.focus();
};

const menuItems = computed<UiMenuItem[]>(() => {
  const entry = menuEntry.value;
  if (!entry) return [];
  const busy = !!busyOf.value[entry.id];
  const missing = isCredentialMissing(entry);
  return [
    ...(entry.base_url
      ? [{ value: 'details', label: t('settings.providerDetails'), icon: 'info' }]
      : []),
    {
      value: 'refresh',
      label: t('settings.providerRefresh'),
      icon: 'refresh-cw',
      disabled: busy || missing
    },
    ...(entry.auth === 'codex_oauth'
      ? [
          {
            value: 'reconnect',
            label: t('settings.providerReconnect'),
            icon: 'log-in',
            disabled: busy
          }
        ]
      : []),
    {
      value: 'disconnect',
      label: entry.custom
        ? t('settings.providerDelete')
        : missing
          ? t('settings.providerRemoveAccount')
          : t('settings.providerDisconnect'),
      icon: entry.custom ? 'trash' : 'log-out',
      danger: true,
      disabled: busy
    }
  ];
});

const onMenuSelect = (value: string) => {
  const entry = menuEntry.value;
  if (!entry) return;
  if (value === 'details') details.value = entry;
  else if (value === 'refresh') void refresh(entry);
  else if (value === 'reconnect') codexTarget.value = entry;
  else if (value === 'disconnect') void disconnect(entry);
};

onMounted(() => {
  void providersStore.fetchCatalog(true);
});
</script>

<template>
  <section class="stg-page">
    <div v-if="loading && !providersStore.loaded" class="providers-state">
      {{ $t('common.loading') }}
    </div>
    <div
      v-else-if="loadError && !providersStore.loaded"
      class="providers-state providers-state--error"
    >
      <span>{{ loadError }}</span>
      <button type="button" class="providers-btn" @click="providersStore.fetchCatalog(true)">
        {{ $t('common.retry') }}
      </button>
    </div>
    <template v-else>
      <!-- Retain the last successful directory during failed revalidation. -->
      <div v-if="connectedEntries.length" class="providers-section">
        <div class="providers-section-title">
          {{ $t('settings.providersConnectedSection')
          }}<UiErrorIndicator
            :message="loadError"
            :retry="() => providersStore.fetchCatalog(true)"
          />
        </div>
        <div class="stg-card providers-list">
          <div v-for="entry in connectedEntries" :key="entry.id" class="providers-row">
            <ProviderIcon :name="entry.name" :icon-url="entry.icon_url" :mono="!!entry.icon_mono" />
            <div class="providers-row__main">
              <div class="providers-row__name">
                <span class="providers-row__name-text">{{ entry.name }}</span>
                <span v-if="entry.badge" class="providers-badge">{{ entry.badge }}</span>
                <span v-if="entry.custom" class="providers-badge">{{
                  $t('settings.customBadge')
                }}</span>
                <span v-if="entry.local" class="providers-badge">{{
                  $t('settings.localBadge')
                }}</span>
                <span
                  v-if="entry.protocol_note"
                  class="providers-note-marker"
                  tabindex="0"
                  @click.stop="toggleNote(entry.id)"
                  @mouseenter="noteOpenFor = entry.id"
                  @mouseleave="noteOpenFor === entry.id && (noteOpenFor = '')"
                >
                  <svg width="12" height="12" viewBox="0 0 16 16" fill="none" aria-hidden="true">
                    <circle cx="8" cy="8" r="6.5" stroke="currentColor" stroke-width="1.3" />
                    <path
                      d="M8 7v4"
                      stroke="currentColor"
                      stroke-width="1.5"
                      stroke-linecap="round"
                    />
                    <circle cx="8" cy="4.8" r="0.9" fill="currentColor" />
                  </svg>
                  <span v-if="noteOpenFor === entry.id" class="providers-note-tip" role="tooltip">
                    {{ protocolNoteText(entry) }}
                  </span>
                </span>
              </div>
              <div
                class="providers-row__desc"
                :class="{ 'is-warning': isCredentialMissing(entry) }"
              >
                <span>{{ connectedDesc(entry) }}</span>
                <UiErrorIndicator
                  :message="providersStore.refreshErrors[entry.id] || entry.models_error"
                  :label="entry.name"
                  :silent="codexTarget?.id === entry.id"
                  :busy="!!busyOf[entry.id]"
                  :retry="isCredentialMissing(entry) ? undefined : () => refresh(entry)"
                />
              </div>
            </div>
            <UiIconButton
              icon="ellipsis"
              :aria-busy="!!busyOf[entry.id]"
              :label="$t('settings.providerActions', { name: entry.name })"
              :aria-expanded="menuEntry?.id === entry.id"
              aria-haspopup="menu"
              @click="openMenu(entry, $event)"
            />
          </div>
        </div>
      </div>

      <!-- 添加提供商（目录 + 自定义入口行） -->
      <div class="providers-section">
        <div class="providers-section-title">{{ $t('settings.providersCatalogSection') }}</div>
        <div class="providers-section-desc">
          {{ $t('settings.providersCatalogDesc')
          }}<UiErrorIndicator
            v-if="!connectedEntries.length"
            :message="loadError"
            :retry="() => providersStore.fetchCatalog(true)"
          />
        </div>
        <div class="stg-card providers-list">
          <div v-for="entry in catalogEntries" :key="entry.id" class="providers-row">
            <ProviderIcon :name="entry.name" :icon-url="entry.icon_url" :mono="!!entry.icon_mono" />
            <div class="providers-row__main">
              <div class="providers-row__name">
                <span class="providers-row__name-text">{{ entry.name }}</span>
                <span v-if="entry.badge" class="providers-badge">{{ entry.badge }}</span>
                <span v-if="entry.local" class="providers-badge">{{
                  $t('settings.localBadge')
                }}</span>
                <span
                  v-if="entry.protocol_note"
                  class="providers-note-marker"
                  tabindex="0"
                  @click.stop="toggleNote(entry.id)"
                  @mouseenter="noteOpenFor = entry.id"
                  @mouseleave="noteOpenFor === entry.id && (noteOpenFor = '')"
                >
                  <svg width="12" height="12" viewBox="0 0 16 16" fill="none" aria-hidden="true">
                    <circle cx="8" cy="8" r="6.5" stroke="currentColor" stroke-width="1.3" />
                    <path
                      d="M8 7v4"
                      stroke="currentColor"
                      stroke-width="1.5"
                      stroke-linecap="round"
                    />
                    <circle cx="8" cy="4.8" r="0.9" fill="currentColor" />
                  </svg>
                  <span v-if="noteOpenFor === entry.id" class="providers-note-tip" role="tooltip">
                    {{ protocolNoteText(entry) }}
                  </span>
                </span>
              </div>
              <div class="providers-row__desc mono-url">{{ entry.base_url }}</div>
            </div>
            <button
              type="button"
              class="providers-btn"
              :disabled="!!busyOf[entry.id] || entry.can_add === false"
              @click="openConnect(entry)"
            >
              {{
                busyOf[entry.id] === 'connect' ? $t('settings.providerConnecting') : addLabel(entry)
              }}
            </button>
          </div>

          <!-- 自定义提供商入口行 -->
          <div class="providers-row">
            <span class="providers-custom-icon" aria-hidden="true">✦</span>
            <div class="providers-row__main">
              <div class="providers-row__name">
                <span class="providers-row__name-text">{{
                  $t('settings.customProviderTitle')
                }}</span>
                <span class="providers-badge">{{ $t('settings.customProviderBadge') }}</span>
              </div>
              <div class="providers-row__desc">{{ $t('settings.customProviderDesc') }}</div>
            </div>
            <button type="button" class="providers-btn" @click="customDialogOpen = true">
              {{ $t('settings.providerConnect') }}
            </button>
          </div>
        </div>
      </div>
    </template>

    <UiMenu
      :open="!!menuEntry"
      :anchor="menuAnchor"
      :items="menuItems"
      actions
      align-end
      :label="menuEntry?.name"
      @select="onMenuSelect"
      @close="closeMenu"
    />

    <!-- 弹窗 -->
    <UiDialog :open="!!details" :title="details?.name || ''" @close="details = null">
      <div class="ui-dialog-field">
        <span class="ui-dialog-label">{{ $t('settings.fieldBaseUrl') }}</span>
        <pre class="ui-dialog-code">{{ details?.base_url }}</pre>
      </div>
    </UiDialog>
    <ConnectDialog v-if="connectTarget" :entry="connectTarget" @close="connectTarget = null" />
    <CodexConnectDialog v-if="codexTarget" :entry="codexTarget" @close="codexTarget = null" />
    <CustomProviderDialog v-if="customDialogOpen" @close="customDialogOpen = false" />
  </section>
</template>

<style scoped>
.providers-state {
  padding: 14px 0;
  font-size: 13px;
  color: var(--text-tertiary);
  display: flex;
  align-items: center;
  gap: 10px;
}

.providers-state--error {
  color: var(--state-danger);
}

.providers-section + .providers-section {
  margin-top: 28px;
}

/* 分组小标题与说明：同设置页分组小标题（12/600），左缩进 16 与卡内文字对齐 */
.providers-section-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--text-secondary);
  line-height: 24px;
  padding: 0 16px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.providers-section-desc {
  font-size: 12px;
  line-height: 18px;
  color: var(--text-tertiary);
  padding: 0 16px;
}

/* 列表卡片（DESIGN.md §6.9）：行间 2px；行内有按钮，整行不做 hover（§3 禁止 hover 套 hover）；
   卡片左右内边距 6 + 行内边距 10 = 文字距卡片边 16 */
.providers-list {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 2px;
  margin-top: 8px;
  padding: 4px 6px;
}

.providers-row {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px;
  min-height: 64px;
}

.providers-row__main {
  flex: 1;
  min-width: 0;
}

.providers-row__name {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 20px;
  min-width: 0;
}

.providers-row__name-text {
  font-size: 14px;
  font-weight: 500;
  color: var(--text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.providers-row__desc {
  font-size: 12px;
  color: var(--text-tertiary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  margin-top: 2px;
}

.providers-row__desc.is-warning {
  color: var(--state-warning);
}

.providers-row__desc.mono-url {
  font-family: ui-monospace, 'SF Mono', Menlo, Consolas, monospace;
  font-size: 12px;
}

.providers-row__desc:not(.mono-url) {
  display: flex;
  align-items: center;
  height: 20px;
}
.providers-row__desc > span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.providers-row [aria-busy='true'] {
  opacity: 0.55;
}

.providers-badge {
  font-size: 11px;
  color: var(--text-tertiary);
  background: var(--badge-bg);
  border-radius: 4px;
  padding: 1px 6px;
  line-height: 16px;
  height: 18px;
  display: inline-flex;
  align-items: center;
  font-weight: 400;
  flex-shrink: 0;
}

/* ── protocol_note 提示标记 + 自定义 tooltip ── */
.providers-note-marker {
  position: relative;
  width: 18px;
  height: 18px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--state-warning);
  cursor: pointer;
  flex-shrink: 0;
}

.providers-note-tip {
  position: absolute;
  left: 50%;
  bottom: calc(100% + 6px);
  transform: translateX(-50%);
  max-width: 260px;
  width: max-content;
  padding: 6px 10px;
  border-radius: 6px;
  background: var(--surface-panel);
  border: 1px solid var(--border-default);
  box-shadow: var(--shadow-mid);
  color: var(--text-secondary);
  font-size: 12px;
  line-height: 1.5;
  white-space: normal;
  z-index: 10;
}

/* ── 右侧状态区 ── */
/* ── 按钮（对齐设计稿 .btn.sm） ── */
.providers-btn {
  height: 28px;
  padding: 0 10px;
  border-radius: 8px;
  font-size: 12px;
  font-weight: 500;
  border: 0;
  color: var(--text-primary);
  background: var(--surface-soft);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  white-space: nowrap;
  flex-shrink: 0;
  cursor: pointer;
}

.providers-btn:hover:not(:disabled) {
  background: var(--surface-muted);
}

.providers-btn:disabled {
  opacity: 0.5;
  cursor: default;
}

.providers-btn--danger {
  color: var(--state-danger);
}

.providers-custom-icon {
  width: 36px;
  height: 36px;
  border-radius: 8px;
  flex-shrink: 0;
  background: var(--surface-card);
  border: 1px solid var(--border-default);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 16px;
  color: var(--text-secondary);
  line-height: 1;
}
</style>
