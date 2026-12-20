<template>
  <aside
    ref="dockRef"
    class="quick-dock"
    :class="{
      'quick-dock--empty': !settingsReady || !hasContent || userCollapsed,
      'quick-dock--no-anim': noAnim && !computerMotion
    }"
  >
    <div ref="scrollRef" class="quick-dock__scroll" @scroll.passive="handleStackScroll">
      <GoalWindow
        :task-busy="taskBusy"
        @continue="$emit('continue-goal')"
        @close-goal="$emit('close-goal')"
        @pause="$emit('pause-goal')"
      />
      <WorkflowWindow />
      <Transition
        :css="computerMotion"
        enter-active-class="qd-window-enter"
        leave-active-class="qd-window-exit"
        @before-leave="disableLeavingCard"
      >
        <ComputerPanel v-if="showComputerCard" :key="computer.epoch" />
      </Transition>
      <TodoWindow />
      <RunnerWindow kind="agent" data-quick-dock-section="agents" />
      <RunnerWindow kind="cmd" />
      <FileWindow />
      <!-- 预览窗口：桌面端已停用（网页链接改走内置浏览器），不展示也不计入内容判定 -->
      <PreviewWindow v-if="!desktopShell" />
    </div>

    <!-- 详情面板（fixed 浮在列左侧） -->
    <RunnerDetailPanel />

    <!-- 全局 ⋯ 菜单（fixed 单例）；Transition 提供进入/离开动画，
         离开期间用 effectiveMenu 快照保持内容与定位不变。
         移动端 Teleport 到 body：摆脱悬浮层 backdrop-filter 包含块与 sheet 裁剪，
         保证菜单按按钮的视口坐标精确落位（2026-09-24 移动端改造） -->
    <Teleport to="body" :disabled="!isMobileViewport">
      <Transition name="qd-menu">
        <div
          v-if="menu"
          class="qd-menu"
          :class="{ 'qd-menu--above': menuFlipped }"
          :style="menuStyle"
          @click.stop
        >
          <template v-if="effectiveMenu?.type === 'runner'">
            <!-- 子智能体：软停止（取消当前轮次，保留实例与上下文，可继续发消息） -->
            <button
              v-if="effectiveMenu.kind === 'agent'"
              class="qd-menu__item"
              :disabled="!menuTargetStoppable"
              @click="stopRunner"
            >
              {{ $t('quickdock.menuStop') }}
            </button>
            <button
              class="qd-menu__item qd-menu__item--danger"
              :disabled="!menuTargetRunning"
              @click="killRunner"
            >
              {{ $t('quickdock.menuForceStop') }}
            </button>
          </template>
          <template v-else>
            <button class="qd-menu__item" @click="downloadFile">{{ $t('common.download') }}</button>
            <button v-if="hostMode" class="qd-menu__item" @click="revealInManager">
              {{ $t('quickdock.menuRevealInManager') }}
            </button>
            <button class="qd-menu__item" @click="copyPath">
              {{ $t('quickdock.menuCopyPath') }}
            </button>
          </template>
        </div>
      </Transition>
    </Teleport>
  </aside>
</template>

<script setup lang="ts">
import ComputerPanel from '@/components/computer-use/ComputerPanel.vue';
import { useComputerStore } from '@/stores/computerUse';
import { isViewVisible } from '@/app/methods/ui/viewVisibility';
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { t } from '@/locales';
import { displayFilePath } from '@/utils/fileOrigin';
import { fileConversation, fileRequestUrl } from '@/app/methods/workspaceRequestScope';
import { downloadWorkspaceFile } from '@/utils/downloadFile';
import { scrollToSubAgentCard } from './navigation';
import { canAutoExpandQuickDock } from './autoExpansion';
import {
  useQuickDockStore,
  persistQuickDockHadContent,
  persistQuickDockConvContent,
  type QuickDockMenuState
} from '@/stores/quickDock';
import { useSubAgentStore } from '@/stores/subAgent';
import { useBackgroundCommandStore } from '@/stores/backgroundCommand';
import { useConversationStore } from '@/stores/conversation';
import { useUiStore } from '@/stores/ui';
import { usePersonalizationStore, hasCachedQuickDockAutoExpand } from '@/stores/personalization';
import { useFileStore } from '@/stores/file';
import { useWorkflowStore } from '@/stores/workflow';
import { usePreviewStore } from '@/stores/preview';
import { isDesktopShell } from '@/utils/desktopPlatform';
import TodoWindow from './TodoWindow.vue';
import WorkflowWindow from './WorkflowWindow.vue';
import RunnerWindow from './RunnerWindow.vue';
import RunnerDetailPanel from './RunnerDetailPanel.vue';
import FileWindow from './FileWindow.vue';
import PreviewWindow from './PreviewWindow.vue';

/**
 * 快捷窗口（Quick Dock）容器
 * 对话区右侧占位列：工作流 / 待办 / 子智能体 / 后台指令 / 文件 五个窗口上下排布。
 * 同时负责：全局 ⋯ 菜单、Esc 分层关闭、列表轮询、对话切换重置。
 */

import GoalWindow from './GoalWindow.vue';

const props = defineProps<{ hostMode: boolean; taskBusy?: boolean }>();
defineEmits<{
  (event: 'continue-goal'): void;
  (event: 'close-goal'): void;
  (event: 'pause-goal'): void;
}>();

const quickDock = useQuickDockStore();
const subAgentStore = useSubAgentStore();
const bgStore = useBackgroundCommandStore();
const conversationStore = useConversationStore();
const uiStore = useUiStore();
const { isMobileViewport } = storeToRefs(uiStore);
const fileStore = useFileStore();
const workflowStore = useWorkflowStore();
const personalizationStore = usePersonalizationStore();
/** 桌面壳内预览窗口整体停用（数据仍回填，只是不渲染） */
const desktopShell = isDesktopShell();

// hasContent / userCollapsed 提升到 store：App.vue 的展开收起按钮共用同一判定
const { menu, hasContent, userCollapsed } = storeToRefs(quickDock);
const dockRef = ref<HTMLElement | null>(null);
const scrollRef = ref<HTMLElement | null>(null);
defineExpose({ scrollToSubAgents: () => scrollToSubAgentCard(scrollRef.value) });

// 收起时关掉所有瞬态面板（详情/文件预览/菜单），避免固定定位的详情面板悬空；
// 预览窗口与快捷面板绑定，一并关闭（联动关闭不抑制后续自动展开）
watch(userCollapsed, (collapsed) => {
  if (collapsed) {
    quickDock.resetTransient();
    usePreviewStore().closeWithQuickDock();
  }
});

/** 快捷窗口自动展开设置（个人空间·外观与显示，默认是；为否则只能手动点击按钮展开） */
const autoExpand = computed(() => personalizationStore.form.quick_dock_auto_expand !== false);

/**
 * 个性化设置是否就绪。有本地缓存时首帧即就绪（表单已从缓存同步初始化，
 * 与主题缓存同理）；无缓存（首次使用）或接口失败时退化为等待接口/按默认值呈现。
 * 就绪前强制空态（宽 0 不可见）：否则手动模式会先渲染展开态再纠正。
 */
const settingsReady = computed(
  () =>
    hasCachedQuickDockAutoExpand() || personalizationStore.loaded || !!personalizationStore.error
);

/**
 * 无过渡窗口（quick-dock--no-anim）：禁用容器展开/收起过渡，窗口内状态校正瞬间完成。
 * 两个开启时机：
 * 1. 初始加载：设置与首批内容（子智能体/后台指令/bootstrap 回填/待办）异步到达，
 *    若不禁用会播「先空再展开」/「先展开再收起」动画；
 * 2. 切换对话：旧内容刻意保留至新对话 bootstrap 回填（防「先收再放」），回填后
 *    内容有无翻转同样不能播动画，需瞬间切换成新对话的收起/展开状态。
 * 窗口关闭条件：新一轮回填到齐（同步序号推进）+ 短宽限；超时强制关闭防挂起。
 */
const noAnim = ref(true);
/** 回填到齐后的短宽限：合并同批次略晚到达的其余数据（如子智能体刷新） */
const SYNC_SETTLE_GRACE_MS = 300;
/** 兜底上限：回填异常慢/失败时也不能永久禁用过渡（到点强制关闭窗口） */
const NO_ANIM_CAP_MS = 3000;

/** 窗口代数：重开窗口会使上一代未完成的 rAF 回调失效 */
let windowGeneration = 0;
/** 开窗时捕获的同步进度：序号超过它才算「新一轮回填已到齐」 */
let gateTarget: { filesSeq: number; todoSeq: number } | null = null;
let gateWatchStop: (() => void) | null = null;
let releaseTimer: ReturnType<typeof setTimeout> | null = null;
let forceTimer: ReturnType<typeof setTimeout> | null = null;
/** 首批子智能体/后台指令拉取未完成前不关闭初始窗口（它们也参与 hasContent） */
let initialRefreshPending = true;

function gatesPassed(): boolean {
  if (initialRefreshPending) {
    return false;
  }
  if (!gateTarget) {
    return true;
  }
  return quickDock.filesSyncSeq > gateTarget.filesSeq && fileStore.todoSyncSeq > gateTarget.todoSeq;
}

function clearWindowTimers() {
  if (releaseTimer !== null) {
    clearTimeout(releaseTimer);
    releaseTimer = null;
  }
  if (forceTimer !== null) {
    clearTimeout(forceTimer);
    forceTimer = null;
  }
}

/** 开启/重开无过渡窗口：捕获当前同步进度，等新一轮回填到齐后关闭 */
function openNoAnimWindow() {
  windowGeneration += 1;
  noAnim.value = true;
  gateTarget = { filesSeq: quickDock.filesSyncSeq, todoSeq: fileStore.todoSyncSeq };
  clearWindowTimers();
  if (!gateWatchStop) {
    gateWatchStop = watch(
      () => [quickDock.filesSyncSeq, fileStore.todoSyncSeq],
      () => {
        scheduleReleaseIfSynced();
      }
    );
  }
  scheduleReleaseIfSynced();
  forceTimer = setTimeout(() => {
    releaseNoAnim(true);
  }, NO_ANIM_CAP_MS);
}

function scheduleReleaseIfSynced() {
  if (!noAnim.value || !gatesPassed()) {
    return;
  }
  if (releaseTimer !== null) {
    clearTimeout(releaseTimer);
  }
  releaseTimer = setTimeout(() => {
    releaseTimer = null;
    releaseNoAnim();
  }, SYNC_SETTLE_GRACE_MS);
}

function releaseNoAnim(force = false) {
  if (!noAnim.value || (!force && !gatesPassed())) {
    return;
  }
  clearWindowTimers();
  if (gateWatchStop) {
    gateWatchStop();
    gateWatchStop = null;
  }
  gateTarget = null;
  // 顺带结束首帧乐观内容标记（幂等）：此后 hasContent 只看真实状态
  quickDock.settleInitialContent();
  // 双 rAF：先把最终状态无过渡绘制一帧，再恢复过渡，避免恢复瞬间补播动画；
  // 期间若重开了窗口（代数变化），本次恢复作废
  const generation = windowGeneration;
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      if (generation === windowGeneration) {
        noAnim.value = false;
      }
    });
  });
}

function syncAutoExpansion(preserveOpen = false) {
  if (autoExpand.value && preserveOpen && !userCollapsed.value) return;
  // 移动端整层由用户点击打开，不占用对话宽度；这里只约束桌面占位列。
  const hasRoom = isMobileViewport.value || canAutoExpandQuickDock(dockRef.value);
  quickDock.userCollapsed = !settingsReady.value || !autoExpand.value || !hasRoom;
}

// 新内容、切换回填和首次挂载统一检查实际空间；挂载前测不到宽度时先收起。
// 用户手动展开后，内容集合不清空就保持展开，不因宽度变化强制关闭。
watch(hasContent, () => syncAutoExpansion(), { immediate: true });

// 设置开启与设置首次就绪也必须通过宽度检查，已经展开的面板保持原状。
watch([autoExpand, settingsReady], () => syncAutoExpansion(true));

// The first desktop summary restores the session silently. Subsequent targets can
// arrive while file and todo hydration still suppresses the dock's width transition.
const computer = useComputerStore();
const showComputerCard = computed(
  () =>
    computer.showDockCard && settingsReady.value && (!userCollapsed.value || isMobileViewport.value)
);
const computerMotion = ref(false);
// Reset the exception if a different card changes the column's visibility.
watch(
  [() => computer.epoch, () => computer.hasSummary, showComputerCard, hasContent],
  ([epoch, ready, shown], [previousEpoch, wasReady, wasShown]) => {
    computerMotion.value =
      epoch === previousEpoch &&
      ready &&
      wasReady &&
      shown !== wasShown &&
      isViewVisible() &&
      !document.hidden;
  }
);
function disableLeavingCard(element: Element) {
  if (element instanceof HTMLElement) element.inert = true;
}

// A live-only computer card must never seed an empty column in another session.
watch([() => quickDock.restorableContent, () => quickDock.assumedActive], ([content, assumed]) => {
  if (assumed) return;
  persistQuickDockHadContent(content);
  const convId = conversationStore.currentConversationId;
  if (convId) {
    persistQuickDockConvContent(convId, content);
  }
});

const AGENT_TERMINAL = new Set(['completed', 'failed', 'timeout', 'terminated']);
const CMD_TERMINAL = new Set(['completed', 'failed', 'timeout', 'cancelled']);

/* ---------------- 菜单定位与目标状态 ---------------- */

const MENU_ITEM_HEIGHT = 32; // 选项 32 高、行间 2（DESIGN.md §6.4）
const MENU_ITEM_GAP = 2;
const MENU_CHROME = 10; // 上下 padding 4×2 + border 1×2
const MENU_GAP = 5; // 距触发器 5px（§6.3），与 FileWindow／RunnerWindow 写入的 top 一致
const VIEWPORT_MARGIN = 8;

/** 离开动画期间沿用的最后一份菜单快照（menu 关闭即 null，直接读会让位置/内容在动画中跳变） */
const lastMenu = ref<QuickDockMenuState | null>(null);
watch(
  menu,
  (val) => {
    if (val) {
      lastMenu.value = val;
    }
  },
  { immediate: true }
);
const effectiveMenu = computed(() => menu.value || lastMenu.value);

/** 菜单高度估算：行高固定 32px、行间 2，按类型精确到项数，翻转时才能贴住按钮 */
const menuHeightFor = (count: number) =>
  count * MENU_ITEM_HEIGHT + (count - 1) * MENU_ITEM_GAP + MENU_CHROME;
const menuEstimatedHeight = computed(() => {
  const m = effectiveMenu.value;
  if (!m) {
    return 0;
  }
  if (m.type === 'runner') {
    return menuHeightFor(m.kind === 'agent' ? 2 : 1);
  }
  return menuHeightFor(props.hostMode ? 3 : 2);
});

/** 菜单是否翻转到按钮上方展开（下方放不下且上方更宽裕）；
 *  驱动定位与动画方向（qd-menu--above：从下到上淡入） */
const menuFlipped = computed(() => {
  const m = effectiveMenu.value;
  if (!m) {
    return false;
  }
  const spaceBelow = window.innerHeight - VIEWPORT_MARGIN - m.top;
  const spaceAbove = m.btnTop - MENU_GAP - VIEWPORT_MARGIN;
  return spaceBelow < menuEstimatedHeight.value && spaceAbove > spaceBelow;
});

const menuStyle = computed(() => {
  const m = effectiveMenu.value;
  if (!m) {
    return {};
  }
  const estHeight = menuEstimatedHeight.value;
  const top = menuFlipped.value
    ? Math.max(VIEWPORT_MARGIN, m.btnTop - MENU_GAP - estHeight)
    : Math.min(m.top, window.innerHeight - estHeight - VIEWPORT_MARGIN);
  if (m.alignRight) {
    return { right: `${window.innerWidth - m.left}px`, top: `${top}px` };
  }
  return { left: `${m.left}px`, top: `${top}px` };
});

/** 仅正在执行本轮的子智能体可软停止（idle/终态没有可取消的执行） */
const menuTargetStoppable = computed(() => {
  const m = menu.value;
  if (!m || m.type !== 'runner' || m.kind !== 'agent') {
    return false;
  }
  const agent = subAgentStore.subAgents.find((a) => a.task_id === m.key);
  return (agent?.status || '').toString().toLowerCase() === 'running';
});

const menuTargetRunning = computed(() => {
  const m = menu.value;
  if (!m || m.type !== 'runner') {
    return false;
  }
  if (m.kind === 'agent') {
    const agent = subAgentStore.subAgents.find((a) => a.task_id === m.key);
    const status = (agent?.status || '').toString().toLowerCase();
    return !!agent && !AGENT_TERMINAL.has(status);
  }
  const cmd = bgStore.commands.find((c) => c.command_id === m.key);
  const status = (cmd?.status || '').toString().toLowerCase();
  return !!cmd && !CMD_TERMINAL.has(status);
});

/* ---------------- 菜单动作 ---------------- */

async function stopRunner() {
  const m = menu.value;
  if (!m || m.type !== 'runner' || m.kind !== 'agent') {
    return;
  }
  quickDock.closeMenu();
  const result = await subAgentStore.stopSubAgent(m.key);
  if (!result?.success) {
    uiStore.pushToast({
      message: result?.error || t('quickdock.stopFailed'),
      type: 'error'
    });
  }
}

async function killRunner() {
  const m = menu.value;
  if (!m || m.type !== 'runner') {
    return;
  }
  quickDock.closeMenu();
  const result =
    m.kind === 'agent'
      ? await subAgentStore.terminateSubAgent(m.key)
      : await bgStore.cancelCommand(m.key);
  if (!result?.success) {
    uiStore.pushToast({
      message: result?.error || t('quickdock.killForceStopFailed'),
      type: 'error'
    });
  }
}

function basename(p: string): string {
  return p.split('/').pop() || p;
}

async function downloadFile() {
  const m = menu.value;
  if (!m || m.type !== 'file') {
    return;
  }
  quickDock.closeMenu();
  // 统一入口：桌面壳走宿主原生保存对话框（Windows WebView2 无下载 UI）
  const outcome = await downloadWorkspaceFile({ path: m.key, filename: basename(m.key) });
  if (outcome.status === 'failed') {
    console.warn('[QuickDock] 下载失败:', outcome.error);
  }
}

/** 用系统默认应用打开（候选列表第一个即系统默认 handler） */
async function revealInManager() {
  const m = menu.value;
  if (!m || m.type !== 'file') {
    return;
  }
  const path = m.key;
  quickDock.closeMenu();
  try {
    const conversation = fileConversation(path);
    const resp = await fetch(fileRequestUrl('/api/project/file-open-apps', path));
    const payload = await resp.json().catch(() => ({}));
    if (!resp.ok || !payload?.success) {
      throw new Error(payload?.error || t('quickdock.revealDetectAppsFailed'));
    }
    const apps = Array.isArray(payload?.data?.apps) ? payload.data.apps : [];
    if (!apps.length) {
      throw new Error(t('quickdock.revealNoAppsFound'));
    }
    if (conversation !== fileConversation(path)) return;
    const openResp = await fetch('/api/project/open-file-with-app', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ path, app_id: apps[0].id, conversation_id: conversation })
    });
    const openPayload = await openResp.json().catch(() => ({}));
    if (!openResp.ok || !openPayload?.success) {
      throw new Error(openPayload?.error || t('quickdock.revealOpenFileFailed'));
    }
  } catch (err: any) {
    uiStore.pushToast({
      message: err?.message || t('quickdock.revealOpenFileFailed'),
      type: 'error'
    });
  }
}

async function copyPath() {
  const m = menu.value;
  if (!m || m.type !== 'file') {
    return;
  }
  const path = m.key;
  quickDock.closeMenu();
  const toast = (message: string, type = 'info') =>
    uiStore.pushToast({ message, type, duration: 2000 });
  if (navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(displayFilePath(path));
      toast(t('quickdock.copiedRelativePath'), 'success');
      return;
    } catch {
      // 走 fallback
    }
  }
  const ta = document.createElement('textarea');
  ta.value = displayFilePath(path);
  ta.style.position = 'fixed';
  ta.style.opacity = '0';
  document.body.appendChild(ta);
  ta.select();
  try {
    document.execCommand('copy');
    toast(t('quickdock.copiedRelativePath'), 'success');
  } catch {
    toast(t('common.copyFailed'), 'error');
  }
  ta.remove();
}

/* ---------------- 全局事件：Esc 分层关闭 / 点空白关菜单 / 栈滚动关菜单 ---------------- */

function onKeydown(e: KeyboardEvent) {
  if (e.key !== 'Escape' || e.defaultPrevented) {
    return;
  }
  if (menu.value) {
    quickDock.closeMenu();
    e.preventDefault();
    return;
  }
  if (quickDock.detail) {
    quickDock.closeDetail();
    e.preventDefault();
    return;
  }
  if (quickDock.previewPath) {
    quickDock.closePreview();
    e.preventDefault();
  }
}

function onDocumentClick(e: MouseEvent) {
  if (!menu.value) {
    return;
  }
  const target = e.target as HTMLElement | null;
  if (target?.closest('.qd-menu') || target?.closest('.qd-row-menu-btn')) {
    return;
  }
  quickDock.closeMenu();
}

function handleStackScroll() {
  // 菜单是 fixed 定位不随栈滚动，栈滚动时主动关闭
  if (menu.value) {
    quickDock.closeMenu();
  }
}

/* ---------------- 轮询（常驻，5s）与对话切换 ---------------- */

let pollTimer: ReturnType<typeof setInterval> | null = null;

function refreshAll() {
  void subAgentStore.fetchSubAgents();
  void bgStore.fetchCommands();
}

onMounted(() => {
  syncAutoExpansion(true);
  // 首批内容拉取（同时作为初始无过渡窗口的关闭条件之一）
  const initialRefresh = Promise.allSettled([
    subAgentStore.fetchSubAgents(),
    bgStore.fetchCommands()
  ]);
  pollTimer = setInterval(refreshAll, 5000);
  document.addEventListener('keydown', onKeydown);
  document.addEventListener('click', onDocumentClick);
  // 开启初始无过渡窗口：新一轮回填到齐 + 首批拉取完成后关闭；兜底定时器到点强制关闭
  openNoAnimWindow();
  void initialRefresh.then(() => {
    initialRefreshPending = false;
    scheduleReleaseIfSynced();
  });
});

onBeforeUnmount(() => {
  if (pollTimer) {
    clearInterval(pollTimer);
    pollTimer = null;
  }
  clearWindowTimers();
  document.removeEventListener('keydown', onKeydown);
  document.removeEventListener('click', onDocumentClick);
  quickDock.resetTransient();
});

watch(
  () => conversationStore.currentConversationId,
  () => {
    // 只关瞬态面板；列表数据保留，由 bootstrap（edited_files）与 fetchTodoList 回填覆盖，
    // 避免切换对话时列「先收起再展开」闪烁（/new 场景由 app watcher 负责清空）。
    quickDock.resetTransient();
    // 工作流状态按对话隔离，但不清空——与待办同款「保留至回填」防闪烁：
    // 切到有工作流的对话（含 /new 激活后自动进入新对话）数据一致、无感切换；
    // 切到无工作流的对话由回填结果清空（live=false，不播退出动画）。
    const switchConvId = conversationStore.currentConversationId;
    if (switchConvId) {
      void workflowStore.fetchStatus(switchConvId);
    } else {
      workflowStore.reset();
    }
    refreshAll();
    // 切换期间重开无过渡窗口：新对话回填后的收起/展开状态瞬间切换，不播容器动画。
    // flush:'sync' 保证在 app watcher 清空回填（/new 场景）之前捕获同步序号，
    // 否则序号先推进、门控永远等不到而挂到超时
    openNoAnimWindow();
    // 按缓存乐观假定目标对话的 dock 状态：有内容则切过去即是展开（无动画、无延迟），
    // 无内容则旧内容保留至回填后瞬间收起；缓存在窗口关闭时自我纠正
    quickDock.assumeContentForConversation(conversationStore.currentConversationId);
  },
  { flush: 'sync' }
);
</script>

<style src="./quickdock.css"></style>
