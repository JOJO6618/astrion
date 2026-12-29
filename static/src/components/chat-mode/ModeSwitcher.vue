<template>
  <div ref="menuAnchor" class="mode-switcher">
    <button
      ref="trigger"
      class="mode-switcher__trigger"
      type="button"
      :aria-label="$t('chatMode.mode')"
      aria-haspopup="listbox"
      :aria-expanded="open"
      @click="open = !open"
    >
      <span>Astrion {{ mode === 'chat' ? $t('chatMode.chat') : $t('chatMode.agent') }}</span>
      <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
        <path d="m4 6 4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.5" />
      </svg>
    </button>
    <UiMenu
      :open="open"
      :anchor="menuAnchor"
      match-anchor-width
      :items="options"
      :value="mode"
      :label="$t('chatMode.mode')"
      @select="choose"
      @close="close"
    />
  </div>
</template>
<script setup lang="ts">
import { browserLocation } from '@/utils/browserLocation';
import { computed, ref, watch } from 'vue';
import UiMenu from '@/components/ui/UiMenu.vue';
import { t } from '@/locales';
import { useConversationTabsStore } from '@/stores/conversationTabs';

const props = defineProps<{ mode: 'chat' | 'agent'; collapsed: boolean }>();
const open = ref(false);
const trigger = ref<HTMLButtonElement>();
const menuAnchor = ref<HTMLElement>();
const switching = ref(false);
const options = computed(() => [
  { value: 'agent', label: t('chatMode.agent'), description: t('chatMode.agentDescription') },
  { value: 'chat', label: t('chatMode.chat'), description: t('chatMode.chatDescription') }
]);

function close(restoreFocus = false) {
  open.value = false;
  if (restoreFocus && !props.collapsed) trigger.value?.focus({ preventScroll: true });
}

watch(
  () => props.collapsed,
  (collapsed) => {
    if (collapsed) close();
  }
);

function fallback(mode: 'chat' | 'agent') {
  browserLocation.assign(mode === 'chat' ? '/chat/new' : '/new');
}

async function choose(mode: string) {
  if (mode !== 'chat' && mode !== 'agent') return;
  if (mode === props.mode || switching.value) return;
  const tabs = useConversationTabsStore();
  if (!tabs.enabled) {
    fallback(mode);
    return;
  }
  // 桌面多视图：模式切换 = 切到另一个视图。复用同类型主窗口空白标签，没有才新建
  // （零工作区时 create 返回 no_workspace，保持当前页）。
  const workspaceId = mode === 'agent' ? String(tabs.workspaceId || '') : '';
  switching.value = true;
  try {
    const blank = tabs.mainTabs.find(
      (tab) =>
        tab.kind === 'new' &&
        tab.conversationKind === mode &&
        (mode === 'chat' || tab.workspaceId === workspaceId)
    );
    if (blank) await tabs.showTab(blank.key);
    else await tabs.addNewTab({ conversationKind: mode, workspaceId });
  } catch {
    // 命令失败（网络/冲突）：保持当前视图，标签条会显示同步状态。
  } finally {
    switching.value = false;
  }
}
</script>
<style scoped lang="scss">
.mode-switcher {
  position: relative;
  height: var(--conversation-header-height);
}
.mode-switcher :where(button) {
  height: var(--conversation-header-height);
  border: 0;
  color: var(--text-primary);
  font: inherit;
  cursor: pointer;
}
.mode-switcher__trigger {
  display: flex;
  align-items: center;
  gap: 8px;
  max-width: 100%;
  padding: 0 8px;
  border-radius: 8px;
  background: transparent;
  font-size: 18px;
  font-weight: 600;
}
.mode-switcher__trigger:hover,
.mode-switcher__trigger:focus-visible {
  background: var(--hover-bg);
}
.mode-switcher__trigger:focus-visible {
  outline: 1px solid var(--border-default);
  outline-offset: -1px;
}
.mode-switcher__trigger svg {
  flex: 0 0 auto;
  color: var(--text-secondary);
}
</style>
