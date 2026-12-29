<script setup lang="ts">
import UiNotice from '@/components/ui/UiNotice.vue';
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { Virtualizer } from 'virtua/vue';
import {
  createConversationScrollFollow,
  type ConversationScrollFollow
} from '@/composables/conversationScrollFollow';
import AstaActor from './AstaActor.vue';
import AstaWelcome from './AstaWelcome.vue';
import AstaMessage from './AstaMessage.vue';
import AstaComposer from './AstaComposer.vue';
import AstaAppearanceEditor from './AstaAppearanceEditor.vue';
import AstaResetDialog from './AstaResetDialog.vue';
import UiDialogButton from '@/components/ui/UiDialogButton.vue';
import UiIconButton from '@/components/ui/UiIconButton.vue';
import UiMenu from '@/components/ui/UiMenu.vue';
import ComputerSurface from '@/components/computer-use/ComputerSurface.vue';
import { useAstaStore, astaApi, astaPokeSettingsKey } from '@/stores/asta';
import { useConversationTabsStore } from '@/stores/conversationTabs';
import { usePersonalizationStore } from '@/stores/personalization';
import { nativeBrowserAvailable, useNativeBrowserStore } from '@/stores/nativeBrowser';
import { createActorDock } from './actorDock';
import { createAvatarPokes } from './avatarPokes';
import { t } from '@/locales';
import { useAstaActivity } from './useAstaActivity';
import { useAstaTimeline } from './useAstaTimeline';
import { animateWelcomeHop, WELCOME_SPIN_MS } from './welcomeMotion';
import { useUiStore } from '@/stores/ui';
import { taskErrorToast } from '@/utils/taskErrorToast';
import './asta.scss';
import './welcome.scss';
const emit = defineEmits<{
  navigate: [target: { route?: string; workspaceId?: string; conversationId?: string }];
}>();
const asta = useAstaStore();
const tabs = useConversationTabsStore();
const shell = ref<HTMLElement>();
const footer = ref<HTMLElement>();
const scroller = ref<HTMLElement>();
const flow = ref<HTMLElement>();
const historyHead = ref<HTMLElement>();
const person = ref<HTMLElement>();
const browser = useNativeBrowserStore();
const browserAvailable = nativeBrowserAvailable();
const browserOpen = computed(() => browserAvailable && browser.open);
let dock: ReturnType<typeof createActorDock> | undefined;
// Opening the browser panel narrows this page. Capture the actor before that layout
// lands so its slide back to the top starts where the user saw it.
watch(browserOpen, () => dock?.hold(), { flush: 'pre' });
watch(browserOpen, () => dock?.update(), { flush: 'post' });
const listStartMargin = ref(0);
const editing = ref(false);
const shift = ref(false);
const mounted = ref(false);
const pinned = ref(true);
const moreAnchor = ref<HTMLElement>();
const moreMenu = ref(false);
const clearing = ref(false);
const ui = useUiStore();
// Snapshot errors persist across polls. Notify on a new failure, not on each revision.
watch(
  () => asta.snapshot?.error,
  (message) => {
    if (message) ui.pushToast(taskErrorToast({ message }));
  },
  { immediate: true }
);
const menuItems = computed(() => {
  const disabled = asta.saving || asta.resetBusy;
  const items = [{ value: 'clear', label: t('asta.clearContext'), disabled }];
  const snapshot = asta.snapshot;
  if (
    (snapshot?.error || asta.error) &&
    snapshot?.settings.enabled &&
    !snapshot.welcomed &&
    !snapshot.context_reset_at &&
    !snapshot.running
  ) {
    items.push({ value: 'retry-welcome', label: t('asta.retryWelcome'), disabled });
  }
  if (asta.snapshot?.settings.enabled)
    items.push({ value: 'disable', label: t('asta.disable'), disabled });
  return items;
});
function composerPanel(name: 'appearance' | 'context' | 'clear') {
  if (name === 'appearance') editing.value = true;
  else if (name === 'clear') clearing.value = true;
  else moreMenu.value = true;
}
function selectAction(value: string) {
  moreMenu.value = false;
  if (value === 'clear') clearing.value = true;
  else if (value === 'retry-welcome') {
    void astaApi('/welcome/retry', { method: 'POST' })
      .then(() => asta.load())
      .catch((error) => {
        asta.error = error.message;
      });
  } else if (value === 'disable') void asta.configure({ enabled: false });
}
// Context usage rides along with the snapshot poll, so the menu footer is current when opened.
// The bar is the context itself: filled up to the hard compression ceiling, with a tick where
// idle compression fires. Percentages stay out of the way; the numbers under it are enough.
const contextTokens = computed(() => Math.max(0, asta.snapshot?.context_tokens || 0));
const contextHardLimit = computed(() =>
  Math.max(0, asta.snapshot?.settings.hard_compression_tokens || 0)
);
const compactTokens = (value: number) => {
  const num = Math.max(0, Number(value || 0));
  if (num < 1000) return `${Math.round(num)}`;
  const raw = num / 1000;
  return `${raw >= 100 ? Math.round(raw) : raw.toFixed(1).replace(/\.0$/, '')}k`;
};
const contextUsage = computed(() => {
  const current = compactTokens(contextTokens.value);
  return contextHardLimit.value > 0
    ? `${current}/${compactTokens(contextHardLimit.value)}`
    : current;
});
const contextFill = computed(() =>
  contextHardLimit.value > 0
    ? Math.min(100, (contextTokens.value / contextHardLimit.value) * 100)
    : 0
);
const contextIdleMark = computed(() => {
  const idle = Math.max(0, asta.snapshot?.settings.idle_compression_tokens || 0);
  if (!contextHardLimit.value || !idle || idle >= contextHardLimit.value) return null;
  return (idle / contextHardLimit.value) * 100;
});
const contextIdleTitle = computed(() =>
  t('asta.contextIdleMark', {
    tokens: compactTokens(asta.snapshot?.settings.idle_compression_tokens || 0)
  })
);
const { animation: actorState, timelineActivity } = useAstaActivity(
  () => asta.snapshot,
  (id) => asta.messages.some((message) => message.id === id && message.status === 'sent')
);
const actorReady = ref(false);
const avatarPokes = createAvatarPokes((poke) =>
  astaApi('/avatar-poke', {
    method: 'POST',
    body: JSON.stringify(poke),
    signal: AbortSignal.timeout(5_000)
  })
);
const canNotifyPokes = computed(
  () => !!asta.snapshot?.settings.enabled && !asta.snapshot.settings.free_pokes && !asta.resetBusy
);
watch(
  [canNotifyPokes, () => asta.snapshot?.conversation_id, () => asta.snapshot?.context_reset_at],
  avatarPokes.reset,
  { flush: 'sync' }
);
function refreshPokeSettings(event: StorageEvent) {
  if (event.key !== astaPokeSettingsKey) return;
  avatarPokes.reset();
  void asta.load();
}
function pokeAvatar() {
  const snapshot = asta.snapshot;
  if (snapshot && canNotifyPokes.value && !asta.saving) {
    void avatarPokes.record(snapshot.conversation_id, snapshot.context_reset_at);
  }
}
const deckReady = ref(false);
const welcomeReady = computed(() => actorReady.value && deckReady.value);
const welcomePhase = ref<'idle' | 'enabling' | 'leaving'>('idle');
const welcomePose = ref('idle');
const needsWelcome = computed(() => {
  const snapshot = asta.snapshot;
  return (
    !!snapshot && !snapshot.settings.enabled && !snapshot.welcomed && !snapshot.context_reset_at
  );
});
const welcoming = computed(() => needsWelcome.value || welcomePhase.value === 'enabling');
const showWelcome = computed(() => welcoming.value || welcomePhase.value === 'leaving');
let hop: Animation | undefined;
let spinTimer: ReturnType<typeof setTimeout> | undefined;
let finishSpin: (() => void) | undefined;
watch(showWelcome, (visible) => {
  if (!visible) {
    deckReady.value = false;
    welcomePose.value = 'idle';
  }
});
async function enableFromWelcome() {
  if (!welcomeReady.value || welcomePhase.value !== 'idle' || asta.saving || asta.resetBusy) return;
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  welcomePhase.value = 'enabling';
  if (!reduced) welcomePose.value = 'done';
  const spin = reduced
    ? Promise.resolve()
    : new Promise<void>((resolve) => {
        finishSpin = resolve;
        spinTimer = setTimeout(resolve, WELCOME_SPIN_MS);
      });
  const enabled = await asta.configure({ enabled: true });
  if (enabled) await spin;
  clearTimeout(spinTimer);
  finishSpin = undefined;
  if (disposed) return;
  welcomePose.value = 'idle';
  if (!enabled || reduced || !person.value) {
    welcomePhase.value = 'idle';
    return;
  }
  const element = person.value;
  const from = element.getBoundingClientRect();
  welcomePhase.value = 'leaving';
  await nextTick();
  if (disposed) return;
  updateFooterLayout();
  const to = element.getBoundingClientRect();
  if (from.width && from.height && to.width && to.height) {
    hop = animateWelcomeHop(element, from, to);
    await hop.finished.catch(() => {});
    hop = undefined;
  }
  if (!disposed) welcomePhase.value = 'idle';
}
const timeline = useAstaTimeline(
  asta,
  () => timelineActivity.value,
  () => mounted.value && asta.historyReady && !shift.value
);
const { rows } = timeline;
let disposed = false;
let timer: ReturnType<typeof setTimeout> | undefined;
let follower: ConversationScrollFollow | undefined;
let footerObserver: ResizeObserver | undefined;
let viewportObserver: ResizeObserver | undefined;
// As in ChatArea, finish virtua's measurement/compensation batch before writing
// the DOM bottom. Content growth never changes the user's follow lock.
function follow() {
  queueMicrotask(() => {
    if (!disposed) follower?.requestFollow();
  });
}
function updateFooterLayout() {
  const panel = shell.value;
  const element = footer.value;
  if (!panel || !element) return;
  const composer = element.querySelector<HTMLElement>('.asta-compose-shell');
  let composerOverlap = 0;
  if (composer) {
    const topRadius = Number.parseFloat(getComputedStyle(composer).borderTopLeftRadius) || 0;
    composerOverlap = Math.max(0, composer.getBoundingClientRect().height - topRadius);
  }
  panel.style.setProperty('--asta-footer-height', `${element.offsetHeight}px`);
  panel.style.setProperty('--asta-composer-overlap', `${composerOverlap}px`);
  follower?.layoutChanged();
}
watch(() => asta.snapshot?.settings.enabled === false, updateFooterLayout, { flush: 'post' });
// `pre` flush: runs before the new rows render, so arrive() reads the distance the
// user was actually at. A new tail row (not a history prepend) is an arrival.
watch(
  rows,
  (current, previous) => {
    const tail = current.at(-1);
    if (tail && !previous.some((row) => row.key === tail.key)) follower?.arrive();
    else follow();
  },
  { flush: 'pre' }
);
function stamp(createdAt: number, index: number) {
  const previous = rows.value[index - 1];
  const date = new Date(createdAt * 1000);
  if (
    !previous ||
    createdAt - previous.createdAt > 1800 ||
    date.toDateString() !== new Date(previous.createdAt * 1000).toDateString()
  )
    return date.toLocaleString([], {
      month: 'short',
      day: 'numeric',
      hour: '2-digit',
      minute: '2-digit'
    });
  return '';
}
async function older() {
  if (!asta.more || asta.loadingHistory) return;
  follower?.escape('history');
  follower?.markProgrammatic();
  shift.value = true;
  try {
    await asta.history(true);
    await nextTick();
    follower?.markProgrammatic();
  } catch (error) {
    if (!disposed) asta.error = (error as Error).message;
  } finally {
    if (!disposed) shift.value = false;
  }
}
function scroll() {
  const element = scroller.value;
  if (!element) return;
  if (!pinned.value && element.scrollTop < 110) void older();
}
const timelineError = ref('');
async function poll() {
  if (disposed) return;
  try {
    await asta.load();
    if (!disposed && !shift.value) {
      const revision = asta.revision;
      await timeline.refresh();
      if (!disposed) timelineError.value = '';
      if (!disposed && asta.revision !== revision) follow();
    }
  } catch (error) {
    if (!disposed) timelineError.value = (error as Error).message;
  } finally {
    if (!disposed)
      timer = setTimeout(
        poll,
        document.hidden || asta.snapshot?.settings.enabled === false ? 5000 : 700
      );
  }
}
async function navigate(target: { route?: string; workspaceId?: string; conversationId?: string }) {
  if (tabs.enabled) {
    try {
      if (target.route) await tabs.openPage(target.route);
      else if (target.workspaceId && target.conversationId)
        await tabs.openConversationTab({
          workspaceId: target.workspaceId,
          conversationId: target.conversationId
        });
    } catch (error) {
      asta.error = (error as Error).message;
    }
  } else emit('navigate', target);
}
onMounted(async () => {
  window.addEventListener('storage', refreshPokeSettings);
  if (shell.value && person.value)
    dock = createActorDock({
      shell: shell.value,
      person: person.value,
      browserOpen: () => browserOpen.value
    });
  const personal = usePersonalizationStore();
  if (!personal.loaded) void personal.fetchPersonalization();
  try {
    await asta.load();
    if (!disposed && !asta.historyReady) await asta.history();
  } catch (error) {
    if (!disposed) asta.error = (error as Error).message;
  }
  if (disposed) return;
  let headHeight: number | null = null;
  const updateListGeometry = () => {
    const element = scroller.value;
    if (!element) return;
    shell.value?.style.setProperty(
      '--asta-scrollbar-width',
      `${Math.max(0, element.offsetWidth - element.clientWidth)}px`
    );
    // virtua receives the scroll position in scroller coordinates. Account for
    // the space before the first item so rows can scroll behind the header.
    const nextHead = historyHead.value?.getBoundingClientRect().height ?? 0;
    // Use the difference between rounded offsets. Repeated fractional scrollTop
    // writes during the transition would otherwise accumulate rounding drift.
    const nextOffset = Math.round(nextHead);
    if (headHeight !== null && nextOffset !== headHeight && !pinned.value) {
      follower?.markProgrammatic();
      element.scrollTop += nextOffset - headHeight;
    }
    headHeight = nextOffset;
    listStartMargin.value = nextHead;
  };
  updateListGeometry();
  mounted.value = true;
  await nextTick();
  if (disposed) return;
  if (scroller.value && flow.value) {
    viewportObserver = new ResizeObserver(updateListGeometry);
    viewportObserver.observe(scroller.value);
    if (historyHead.value) viewportObserver.observe(historyHead.value, { box: 'border-box' });
    follower = createConversationScrollFollow(scroller.value, {
      content: flow.value,
      isLocked: () => pinned.value,
      setLocked: (value) => {
        pinned.value = value;
      },
      isCurrent: () => !disposed && !shift.value,
      spacerHeight: () => footer.value?.offsetHeight || 0
    });
    follower.reset();
  }
  if (footer.value) {
    updateFooterLayout();
    footerObserver = new ResizeObserver(updateFooterLayout);
    footerObserver.observe(footer.value, { box: 'border-box' });
  }
  void poll();
});
onBeforeUnmount(() => {
  disposed = true;
  window.removeEventListener('storage', refreshPokeSettings);
  avatarPokes.reset();
  clearTimeout(spinTimer);
  finishSpin?.();
  hop?.cancel();
  asta.invalidateTimeline();
  clearTimeout(timer);
  follower?.dispose();
  footerObserver?.disconnect();
  viewportObserver?.disconnect();
  dock?.dispose();
});
</script>
<template>
  <main
    v-desktop-conversation-layout
    ref="shell"
    class="asta-shell"
    :class="{
      'is-welcoming': welcoming,
      'is-welcome-ready': welcomeReady,
      'is-welcome-hopping': welcomePhase === 'leaving'
    }"
    :data-follow-state="pinned ? 'locked' : 'escaped'"
  >
    <ComputerSurface
      v-if="asta.snapshot && !welcoming"
      asta
      :workspace="asta.snapshot.workspace_id"
      :conversation="asta.snapshot.conversation_id"
    />
    <div
      ref="scroller"
      class="asta-scroll messages-area"
      :inert="welcoming"
      @scroll.passive="scroll"
      tabindex="0"
    >
      <div ref="flow" class="asta-flow">
        <div ref="historyHead" class="asta-history-head">
          <button v-if="asta.more" type="button" :disabled="asta.loadingHistory" @click="older">
            {{ asta.loadingHistory ? $t('asta.loading') : $t('asta.older') }}
          </button>
        </div>
        <Virtualizer
          v-if="mounted && scroller"
          class="chat-message-list"
          :key="asta.snapshot?.conversation_id"
          :data="rows"
          :scroll-ref="scroller"
          :start-margin="listStartMargin"
          :shift="shift"
          :buffer-size="400"
        >
          <template #default="{ item, index }">
            <AstaMessage
              :key="item.key"
              :message="item.message"
              :activity="item.activity"
              :arrival="item.arrival"
              :created-at="item.createdAt"
              :stamp="stamp(item.createdAt, index)"
              @loaded="follow"
              @customize="editing = true"
              @navigate="navigate"
            />
          </template>
        </Virtualizer>
        <!-- Grows with the docked actor so the newest message lands above it. -->
        <div class="asta-dock-spacer" aria-hidden="true"></div>
      </div>
    </div>
    <!-- Outside the header so it can slide between the top and the composer. -->
    <div ref="person" class="asta-person">
      <AstaActor
        v-if="asta.snapshot"
        :appearance="asta.snapshot.settings.appearance"
        :state="welcoming ? welcomePose : actorState"
        @ready="actorReady = true"
        @poke="pokeAvatar"
      />
      <span v-else-if="!asta.error || asta.loading" class="asta-connection-status" role="status">{{
        $t('asta.connecting')
      }}</span>
      <!-- The name is not shown for now; its entry to appearance settings stays for a later return. -->
      <button type="button" class="asta-name" hidden @click="editing = true">
        {{ asta.snapshot?.name || 'Asta' }}
      </button>
    </div>
    <AstaWelcome
      v-if="showWelcome"
      :ready="welcomeReady"
      :leaving="welcomePhase === 'leaving'"
      :busy="welcomePhase !== 'idle' || asta.saving || asta.resetBusy"
      @ready="deckReady = true"
      @enable="enableFromWelcome"
      @pose="welcomePose = $event"
    />
    <header class="asta-header" :inert="welcoming">
      <span
        v-if="asta.snapshot?.settings.enabled || asta.messages.length"
        ref="moreAnchor"
        class="asta-header-action"
      >
        <UiIconButton
          icon="ellipsis"
          :label="$t('common.moreActions')"
          @click="moreMenu = !moreMenu"
        />
      </span>
    </header>
    <UiMenu
      :open="moreMenu"
      :anchor="moreAnchor"
      :items="menuItems"
      @close="moreMenu = false"
      @select="selectAction"
    >
      <template #footer>
        <div class="asta-context-usage">
          <div
            v-if="contextHardLimit > 0"
            class="asta-context-track"
            role="img"
            :aria-label="`${$t('asta.contextUsage')} ${contextUsage}`"
          >
            <span class="asta-context-fill" :style="{ width: `${contextFill}%` }"></span>
            <span
              v-if="contextIdleMark !== null"
              class="asta-context-mark"
              :style="{ left: `${contextIdleMark}%` }"
              :title="contextIdleTitle"
            ></span>
          </div>
          <div class="asta-context-line">
            <span>{{ $t('asta.contextUsage') }}</span
            ><span class="asta-context-value">{{ contextUsage }}</span>
          </div>
        </div>
      </template>
    </UiMenu>
    <AstaResetDialog :open="clearing" kind="context" @close="clearing = false" />
    <UiNotice :message="timelineError" />
    <UiNotice :message="!editing && asta.error !== asta.snapshot?.error ? asta.error : ''" />
    <footer ref="footer" class="asta-footer" :inert="welcoming">
      <div
        v-if="asta.snapshot && !asta.snapshot.settings.enabled && !welcoming"
        class="asta-enable"
      >
        <UiDialogButton
          variant="primary"
          :disabled="asta.saving || asta.resetBusy"
          @click="asta.configure({ enabled: true })"
          >{{ $t('asta.enable') }}</UiDialogButton
        >
      </div>
      <AstaComposer
        v-else-if="asta.snapshot?.settings.enabled"
        :key="asta.snapshot?.conversation_id"
        @resize="follow"
        @panel="composerPanel"
        @navigate="navigate"
      />
    </footer>
    <AstaAppearanceEditor :open="editing" @close="editing = false" />
  </main>
</template>
