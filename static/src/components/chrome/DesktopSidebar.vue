<template>
  <div ref="rail" class="desktop-sidebar-rail" :class="{ 'is-narrow': isNarrow }">
    <div
      v-if="floating"
      class="desktop-sidebar-dismiss-area"
      aria-hidden="true"
      @click="dismissFloatingPanel()"
    ></div>
    <ConversationSidebar
      desktop-rail
      :collapsed="ui.sidebarCollapsed"
      :chat-mode="chatMode"
      :asta-active="astaActive"
      :icon-style="sidebarIcon"
      :format-time="formatTime"
      :running-tasks="runningTasks"
      :current-conversation-id="conversationId"
      :current-task-in-progress="tabs.activeTab?.running"
      :current-workspace-id="workspaceId"
      :default-workspace-id="defaultWorkspace"
      :workspaces="taskIndex.hostWorkspaces"
      host-workspace-enabled
      :versioning-host-mode="!chatMode"
      :group-by-workspace="grouped"
      :workspace-busy="workspaceBusy"
      :workspace-create-submitting="creatingWorkspace"
      :workspace-error="workspaceError"
      :desktop-browser="browserAvailable ? browserState : undefined"
      @toggle="ui.toggleSidebar()"
      @toggle-browser="toggleBrowser"
      @create="create()"
      @search="updateSearch"
      @search-submit="submitSearch"
      @load-more="loadMore"
      @select-running-task="openRunningTask"
      @select-workspace-conversation="selectConversation"
      @delete="deleteConversation"
      @duplicate="duplicateConversation"
      @switch-workspace="switchWorkspace"
      @create-workspace-conversation="create($event, false)"
      @create-workspace="createWorkspace"
      @delete-workspace="deleteWorkspace"
      @set-default-workspace="setDefaultWorkspace"
      @reveal-workspace="revealWorkspace"
      @rename-workspace="renameWorkspace"
      @open-workflows="openPage('/workflows')"
      @open-schedules="openPage('/schedules')"
      @open-asta="openAsta"
      @open-git="openGit"
    />
  </div>
  <ConfirmDialog />
  <ToastStack />
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { resourceMethods } from '@/app/methods/resources';
import ConversationSidebar from '@/components/sidebar/ConversationSidebar.vue';
import ConfirmDialog from '@/components/shell/ConfirmDialog.vue';
import ToastStack from '@/components/shell/ToastStack.vue';
import { useDesktopUpdateStore } from '@/stores/desktopUpdate';
import { SIDEBAR_COLLAPSED_STORAGE_KEY, useUiStore } from '@/stores/ui';
import { iconSrcStyle, type IconKey } from '@/utils/icons';
import { desktopSidebarBridge, hasDesktopBrowserPanel } from './desktopSidebarBridge';
import { useDesktopSidebarActions } from './useDesktopSidebarActions';
import { useDesktopSidebarData } from './useDesktopSidebarData';

const rail = ref<HTMLElement>();
const ui = useUiStore();
try {
  ui.setSidebarCollapsed(localStorage.getItem(SIDEBAR_COLLAPSED_STORAGE_KEY) !== '0');
} catch {
  /* Keep the default width when storage is unavailable. */
}
const narrowWindow = window.matchMedia('(max-width: 800px)');
const isNarrow = ref(narrowWindow.matches);
const floating = computed(() => isNarrow.value && !ui.sidebarCollapsed);
const bridge = desktopSidebarBridge();
const data = useDesktopSidebarData();
const {
  tabs,
  taskIndex,
  chatMode,
  workspaceId,
  conversationId,
  defaultWorkspace,
  grouped,
  updateSearch,
  submitSearch,
  loadMore
} = data;
const {
  create,
  switchWorkspace,
  openConversation,
  openRunningTask,
  openPage,
  openGit,
  createWorkspace,
  renameWorkspace,
  setDefaultWorkspace,
  revealWorkspace,
  deleteWorkspace,
  deleteConversation,
  duplicateConversation,
  workspaceError,
  workspaceBusy,
  creatingWorkspace
} = useDesktopSidebarActions(data);
const runningTasks = computed(() =>
  taskIndex.runningWorkspaceTasks.filter((task) =>
    chatMode.value ? !task.workspace_id : Boolean(task.workspace_id)
  )
);
const browserAvailable = hasDesktopBrowserPanel();
const browserPanels = ref<Record<string, boolean>>({});
const astaActive = computed(() => tabs.activeTab?.pageType === 'asta');
const browserState = computed(() => ({
  enabled: tabs.activeTab?.kind === 'conv' || tabs.activeTab?.kind === 'new' || astaActive.value,
  open: Boolean(browserPanels.value[tabs.activeKey])
}));
const sidebarIcon = (key: string) => iconSrcStyle(key as IconKey);
const formatTime = resourceMethods.formatTime;
let resize: ResizeObserver | undefined;
let mutations: MutationObserver | undefined;
let frame = 0;
let overlayRaised = false;
let closingFloatingPanel = false;
let stopBrowserState: (() => void) | undefined;

function onWindowWidthChange(event: MediaQueryListEvent) {
  isNarrow.value = event.matches;
}

function dismissFloatingPanel(restoreFocus = true) {
  if (!floating.value) return;
  ui.setSidebarCollapsed(true);
  if (restoreFocus) rail.value?.querySelector<HTMLElement>('.conversation-sidebar-toggle')?.focus();
}

function onKeydown(event: KeyboardEvent) {
  if (event.key !== 'Escape' || event.defaultPrevented || !floating.value || hasSidebarPopup()) return;
  event.preventDefault();
  dismissFloatingPanel();
}

function toggleBrowser() {
  if (!browserState.value.enabled) return;
  dismissFloatingPanel(false);
  bridge?.toggleBrowserPanel?.(tabs.activeKey);
}

function openAsta() {
  dismissFloatingPanel(false);
  void openPage('/asta');
}

function selectConversation(target: { conversationId: string; workspaceId: string }) {
  dismissFloatingPanel(false);
  void openConversation(target);
}

watch(() => tabs.activeKey, (_, previousKey) => {
  if (previousKey) dismissFloatingPanel(false);
});

// These elements are teleported out of the sidebar. Keep the native content and
// browser underneath them until the closing animation removes the element.
const overlays = [
  '.ws-switcher',
  '.personal-menu',
  '.mode-switcher__menu',
  '.workspace-actions-menu.open',
  '.conversation-actions-menu--fixed',
  '.ui-popover',
  '.ui-dialog-scrim',
  '.update-dialog-overlay'
].join(', ');

function hasSidebarPopup() {
  return [...document.querySelectorAll(overlays)].some((element) => element.getClientRects().length > 0);
}

function syncOverlay() {
  if (frame) return;
  frame = requestAnimationFrame(() => {
    frame = 0;
    const raised = floating.value || closingFloatingPanel || hasSidebarPopup();
    if (raised !== overlayRaised) {
      overlayRaised = raised;
      bridge?.setChromeOverlay?.(raised);
    }
  });
}

watch([floating, isNarrow], async ([open, narrow], [wasOpen], onCleanup) => {
  closingFloatingPanel = !open && narrow && wasOpen;
  syncOverlay();
  if (!closingFloatingPanel) return;
  let cancelled = false;
  onCleanup(() => { cancelled = true; });
  const panel = rail.value?.querySelector('#desktop-conversation-panel');
  await Promise.allSettled(panel?.getAnimations().map((animation) => animation.finished) ?? []);
  if (cancelled) return;
  closingFloatingPanel = false;
  syncOverlay();
}, { flush: 'post' });

onMounted(() => {
  useDesktopUpdateStore().checkStartupUpdate();
  narrowWindow.addEventListener('change', onWindowWidthChange);
  window.addEventListener('keydown', onKeydown);
  isNarrow.value = narrowWindow.matches;
  if (rail.value) {
    resize = new ResizeObserver(([entry]) => bridge?.setSidebarWidth?.(entry.contentRect.width));
    resize.observe(rail.value);
  }
  mutations = new MutationObserver(syncOverlay);
  mutations.observe(document.body, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: ['class', 'style', 'hidden']
  });
  syncOverlay();
  stopBrowserState = bridge?.onBrowserPanelState?.(({ key, open }) => {
    browserPanels.value[key] = open;
  });
  void bridge
    ?.browserPanels?.()
    .then((states) => {
      browserPanels.value = { ...states, ...browserPanels.value };
    })
    .catch(() => {});
});
onBeforeUnmount(() => {
  narrowWindow.removeEventListener('change', onWindowWidthChange);
  window.removeEventListener('keydown', onKeydown);
  resize?.disconnect();
  mutations?.disconnect();
  cancelAnimationFrame(frame);
  if (overlayRaised) bridge?.setChromeOverlay?.(false);
  stopBrowserState?.();
});
</script>
