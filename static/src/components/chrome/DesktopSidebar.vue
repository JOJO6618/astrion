<template>
  <div
    ref="rail"
    class="desktop-sidebar-rail"
    :class="{ 'is-floating-layout': floatingLayout, 'is-floating-open': floating }"
  >
    <div
      v-if="floating"
      class="desktop-sidebar-dismiss-area"
      aria-hidden="true"
      @click="dismissFloatingPanel()"
    ></div>
    <ConversationSidebar
      desktop-rail
      :collapsed="expandedLayout === null"
      :chat-mode="chatMode"
      :asta-active="astaActive"
      :icon-style="sidebarIcon"
      :format-time="formatTime"
      :running-tasks="runningTasks"
      :current-conversation-id="conversationId"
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
      @toggle="toggleSidebar"
      @toggle-pointer-enter="openOnHover"
      @toggle-browser="toggleBrowser"
      @create="create()"
      @search="updateSearch"
      @search-submit="submitSearch"
      @load-more="loadMore"
      @select-running-task="openRunningTask"
      @select-workspace-conversation="openConversation"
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
      @open-asta="openPage('/asta')"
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
import {
  desktopSidebarBridge,
  hasDesktopBrowserPanel,
  type SidebarConversationLayout
} from './desktopSidebarBridge';
import { useDesktopSidebarActions } from './useDesktopSidebarActions';
import { useDesktopSidebarData } from './useDesktopSidebarData';

const rail = ref<HTMLElement>();
const ui = useUiStore();
try {
  ui.setSidebarCollapsed(localStorage.getItem(SIDEBAR_COLLAPSED_STORAGE_KEY) !== '0');
} catch {
  /* Keep the default width when storage is unavailable. */
}
const viewportWidth = ref(window.innerWidth);
const expandedSidebarWidth = ref(0);
const conversationWidths = ref<SidebarConversationLayout['widths']>(null);
const conversationWidthTolerance = 100;
const preferFloatingLayout = computed(() => {
  const widths = conversationWidths.value;
  if (!widths) return true;
  // Compare against the fully expanded rail, independent of its current width.
  const available = viewportWidth.value - expandedSidebarWidth.value - widths.occupied;
  return available < widths.full - conversationWidthTolerance;
});
type SidebarLayout = 'floating' | 'pushed';
// Keep the layout chosen on open through its closing transition.
const expandedLayout = ref<SidebarLayout | null>(null);
const closingLayout = ref<SidebarLayout | null>(null);
const floating = computed(() => expandedLayout.value === 'floating');
const floatingLayout = computed(() => {
  const layout = expandedLayout.value ?? closingLayout.value;
  return layout === null ? preferFloatingLayout.value : layout === 'floating';
});
let restorePushedPanel = !ui.sidebarCollapsed;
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
let stopBrowserState: (() => void) | undefined;
let stopConversationLayout: (() => void) | undefined;
let leaveTimer = 0;

function onWindowResize() {
  viewportWidth.value = window.innerWidth;
  bridge?.sidebarLayoutReady?.();
}

function openFloatingPanel() {
  window.clearTimeout(leaveTimer);
  leaveTimer = 0;
  restorePushedPanel = false;
  closingLayout.value = null;
  expandedLayout.value = 'floating';
}

function openPushedPanel() {
  restorePushedPanel = false;
  closingLayout.value = null;
  expandedLayout.value = 'pushed';
  ui.setSidebarCollapsed(false);
}

watch(preferFloatingLayout, (preferFloating) => {
  if (!preferFloating && restorePushedPanel) openPushedPanel();
});

function toggleSidebar() {
  if (expandedLayout.value === 'pushed') {
    closingLayout.value = 'pushed';
    expandedLayout.value = null;
    ui.setSidebarCollapsed(true);
  } else if (floating.value || preferFloatingLayout.value) {
    openFloatingPanel();
  } else {
    openPushedPanel();
  }
}

function openOnHover(event: PointerEvent) {
  if (event.pointerType === 'touch' || closingLayout.value === 'pushed') return;
  if (floating.value || (expandedLayout.value === null && preferFloatingLayout.value))
    openFloatingPanel();
}

function dismissFloatingPanel(restoreFocus = true) {
  window.clearTimeout(leaveTimer);
  leaveTimer = 0;
  if (!floating.value) return;
  closingLayout.value = 'floating';
  expandedLayout.value = null;
  if (restoreFocus)
    rail.value
      ?.querySelector<HTMLElement>('.conversation-sidebar-toggle')
      ?.focus({ preventScroll: true });
}

function onKeydown(event: KeyboardEvent) {
  if (event.key !== 'Escape' || event.defaultPrevented || !floating.value || hasSidebarPopup())
    return;
  event.preventDefault();
  dismissFloatingPanel();
}

function toggleBrowser() {
  if (!browserState.value.enabled) return;
  bridge?.toggleBrowserPanel?.(tabs.activeKey);
}

// These elements are teleported out of the sidebar. Keep the native content and
// browser underneath them until the closing animation removes the element.
const overlays = [
  '.ws-switcher',
  '.personal-menu',
  '.workspace-actions-menu.open',
  '.conversation-actions-menu--fixed',
  '.ui-popover',
  '.ui-dialog-scrim',
  '.update-dialog-overlay'
].join(', ');

const sidebarHoverTargets = [
  '.conversation-sidebar-toggle',
  '.conversation-sidebar-control-header',
  '#desktop-conversation-panel',
  overlays
].join(', ');

function followPointer(event: PointerEvent) {
  if (!floating.value || event.pointerType === 'touch') return;
  const target = event.type === 'pointerout' ? event.relatedTarget : event.target;
  if (target instanceof Element && target.closest(sidebarHoverTargets)) {
    window.clearTimeout(leaveTimer);
    leaveTimer = 0;
  } else if (!leaveTimer) {
    // The rail has a continuous hit area. Allow crossing the separate gap to a teleported menu.
    leaveTimer = window.setTimeout(() => dismissFloatingPanel(false), 100);
  }
}

function hasSidebarPopup() {
  return [...document.querySelectorAll(overlays)].some(
    (element) => element.getClientRects().length > 0
  );
}

function syncOverlay() {
  if (frame) return;
  frame = requestAnimationFrame(() => {
    frame = 0;
    const raised = floating.value || closingLayout.value === 'floating' || hasSidebarPopup();
    if (raised !== overlayRaised) {
      overlayRaised = raised;
      bridge?.setChromeOverlay?.(raised);
    }
  });
}

watch(
  expandedLayout,
  async (openLayout, _, onCleanup) => {
    syncOverlay();
    const closing = closingLayout.value;
    if (openLayout || !closing) return;
    let cancelled = false;
    onCleanup(() => {
      cancelled = true;
    });
    const selector =
      closing === 'floating' ? '#desktop-conversation-panel' : '.conversation-sidebar--desktop';
    const panel = rail.value?.querySelector(selector);
    await Promise.allSettled(panel?.getAnimations().map((animation) => animation.finished) ?? []);
    if (cancelled) return;
    closingLayout.value = null;
    syncOverlay();
  },
  { flush: 'post' }
);

onMounted(() => {
  useDesktopUpdateStore().checkStartupUpdate();
  window.addEventListener('resize', onWindowResize);
  window.addEventListener('keydown', onKeydown);
  document.addEventListener('pointerover', followPointer, true);
  document.addEventListener('pointerout', followPointer, true);
  const sidebar = rail.value?.querySelector('.conversation-sidebar--desktop');
  if (sidebar) {
    const styles = getComputedStyle(sidebar);
    expandedSidebarWidth.value =
      parseFloat(styles.getPropertyValue('--conversation-collapsed-width')) +
      parseFloat(styles.getPropertyValue('--desktop-panel-width'));
  }
  stopConversationLayout = bridge?.onConversationLayout?.(({ widths }) => {
    conversationWidths.value = widths;
  });
  onWindowResize();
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
  window.removeEventListener('resize', onWindowResize);
  window.removeEventListener('keydown', onKeydown);
  document.removeEventListener('pointerover', followPointer, true);
  document.removeEventListener('pointerout', followPointer, true);
  window.clearTimeout(leaveTimer);
  stopConversationLayout?.();
  resize?.disconnect();
  mutations?.disconnect();
  cancelAnimationFrame(frame);
  if (overlayRaised) bridge?.setChromeOverlay?.(false);
  stopBrowserState?.();
});
</script>
