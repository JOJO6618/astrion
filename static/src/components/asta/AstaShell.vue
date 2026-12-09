<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { Virtualizer } from 'virtua/vue';
import { createConversationScrollFollow, type ConversationScrollFollow } from '@/composables/conversationScrollFollow';
import AstaActor from './AstaActor.vue';
import AstaMessage from './AstaMessage.vue';
import AstaComposer from './AstaComposer.vue';
import AstaAppearanceEditor from './AstaAppearanceEditor.vue';
import AstaResetDialog from './AstaResetDialog.vue';
import UiDialogButton from '@/components/ui/UiDialogButton.vue';
import UiIconButton from '@/components/ui/UiIconButton.vue';
import UiMenu from '@/components/ui/UiMenu.vue';
import { useAstaStore, astaApi } from '@/stores/asta';
import { useConversationTabsStore } from '@/stores/conversationTabs';
import { usePersonalizationStore } from '@/stores/personalization';
import { nativeBrowserAvailable, useNativeBrowserStore } from '@/stores/nativeBrowser';
import { createActorDock } from './actorDock';
import { t } from '@/locales';
import { useAstaActivity } from './useAstaActivity';
import './asta.scss';
const emit = defineEmits<{ navigate: [target: { route?: string; workspaceId?: string; conversationId?: string }] }>();
const asta = useAstaStore(); const tabs = useConversationTabsStore();
const shell = ref<HTMLElement>(); const footer = ref<HTMLElement>();
const scroller = ref<HTMLElement>(); const flow = ref<HTMLElement>();
const historyHead = ref<HTMLElement>(); const person = ref<HTMLElement>();
const browser = useNativeBrowserStore(); const browserAvailable = nativeBrowserAvailable();
const browserOpen = computed(() => browserAvailable && browser.open);
let dock: ReturnType<typeof createActorDock> | undefined;
// Opening the browser panel narrows this page. Capture the actor before that layout
// lands so its slide back to the top starts where the user saw it.
watch(browserOpen, () => dock?.hold(), { flush: 'pre' });
watch(browserOpen, () => dock?.update(), { flush: 'post' });
const listStartMargin = ref(0);
const editing = ref(false); const shift = ref(false); const mounted = ref(false); const pinned = ref(true);
const moreAnchor = ref<HTMLElement>(); const moreMenu = ref(false); const clearing = ref(false);
const menuItems = computed(() => {
  const disabled = asta.saving || asta.resetBusy;
  const items = [{ value: 'clear', label: t('asta.clearContext'), disabled }];
  if (asta.snapshot?.settings.enabled) items.push({ value: 'disable', label: t('asta.disable'), disabled });
  return items;
});
function selectAction(value: string) {
  moreMenu.value = false;
  if (value === 'clear') clearing.value = true;
  else void asta.configure({ enabled: false });
}
const { animation: actorState, label: actorLabel } = useAstaActivity(() => asta.snapshot);
let disposed = false; let timer: ReturnType<typeof setTimeout> | undefined;
let follower: ConversationScrollFollow | undefined; let footerObserver: ResizeObserver | undefined; let viewportObserver: ResizeObserver | undefined;
// As in ChatArea, finish virtua's measurement/compensation batch before writing
// the DOM bottom. Content growth never changes the user's follow lock.
function follow() { queueMicrotask(() => { if (!disposed) follower?.requestFollow(); }); }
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
watch(() => asta.messages, (rows, previous) => {
  if (rows.length && rows[rows.length - 1]?.id !== previous[previous.length - 1]?.id) follower?.arrive();
  else if (rows.length !== previous.length || rows.some((row, index) => row !== previous[index])) follow();
}, { flush: 'pre' });
function stamp(index: number) {
  const row = asta.messages[index]; const previous = asta.messages[index - 1];
  const date = new Date(row.created_at * 1000);
  if (!previous || row.created_at - previous.created_at > 1800 || date.toDateString() !== new Date(previous.created_at * 1000).toDateString()) return date.toLocaleString([], { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' });
  return '';
}
async function older() {
  if (!asta.more || asta.loadingHistory) return;
  follower?.escape('history'); follower?.markProgrammatic(); shift.value = true;
  try { await asta.history(true); await nextTick(); follower?.markProgrammatic(); } catch (error) { if (!disposed) asta.error = (error as Error).message; }
  finally { if (!disposed) shift.value = false; }
}
function scroll() {
  const element = scroller.value; if (!element) return;
  if (!pinned.value && element.scrollTop < 110) void older();
}
async function poll() {
  if (disposed) return;
  try {
    await asta.load();
    if (!disposed && !shift.value) {
      const revision = asta.revision;
      await asta.changes();
      if (!disposed && asta.revision !== revision) follow();
    }
  }
  catch (error) { if (!disposed) asta.error = (error as Error).message; }
  finally { if (!disposed) timer = setTimeout(poll, document.hidden || asta.snapshot?.settings.enabled === false ? 5000 : 700); }
}
async function navigate(target: { route?: string; workspaceId?: string; conversationId?: string }) {
  if (tabs.enabled) {
    try { if (target.route) await tabs.openPage(target.route); else if (target.workspaceId && target.conversationId) await tabs.openConversationTab({ workspaceId: target.workspaceId, conversationId: target.conversationId }); }
    catch (error) { asta.error = (error as Error).message; }
  } else emit('navigate', target);
}
onMounted(async () => {
  if (shell.value && person.value) dock = createActorDock({ shell: shell.value, person: person.value, browserOpen: () => browserOpen.value });
  const personal = usePersonalizationStore(); if (!personal.loaded) void personal.fetchPersonalization();
  try { await asta.load(); if (!disposed && !asta.historyReady) await asta.history(); } catch (error) { if (!disposed) asta.error = (error as Error).message; }
  if (disposed) return;
  let headHeight: number | null = null;
  const updateListGeometry = () => {
    const element = scroller.value;
    if (!element) return;
    shell.value?.style.setProperty('--asta-scrollbar-width', `${Math.max(0, element.offsetWidth - element.clientWidth)}px`);
    // virtua receives the scroll position in scroller coordinates. Account for
    // the space before the first item so rows can scroll behind the header.
    const nextHead = historyHead.value?.getBoundingClientRect().height ?? 0;
    // The top space folds while the actor slides to the composer. A reader keeps
    // their line; a pinned bottom is kept by the follower.
    if (headHeight !== null && nextHead !== headHeight && !pinned.value) {
      follower?.markProgrammatic(); element.scrollTop += nextHead - headHeight;
    }
    headHeight = nextHead;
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
      content: flow.value, isLocked: () => pinned.value, setLocked: value => { pinned.value = value; },
      isCurrent: () => !disposed && !shift.value, spacerHeight: () => footer.value?.offsetHeight || 0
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
onBeforeUnmount(() => { disposed = true; asta.invalidateTimeline(); clearTimeout(timer); follower?.dispose(); footerObserver?.disconnect(); viewportObserver?.disconnect(); dock?.dispose(); });
</script>
<template>
  <main ref="shell" class="asta-shell" :data-follow-state="pinned ? 'locked' : 'escaped'">
    <div ref="scroller" class="asta-scroll messages-area" @scroll.passive="scroll" tabindex="0">
      <div ref="flow" class="asta-flow">
        <div ref="historyHead" class="asta-history-head"><button v-if="asta.more" type="button" :disabled="asta.loadingHistory" @click="older">{{ asta.loadingHistory ? $t('asta.loading') : $t('asta.older') }}</button></div>
        <Virtualizer
          v-if="mounted && scroller"
          class="chat-message-list"
          :key="asta.snapshot?.conversation_id"
          :data="asta.messages"
          :scroll-ref="scroller"
          :start-margin="listStartMargin"
          :shift="shift"
          :buffer-size="400"
        >
          <template #default="{ item, index }"><AstaMessage :key="item.id" :message="item" :stamp="stamp(index)" @loaded="follow" @customize="editing = true" @navigate="navigate" /></template>
        </Virtualizer>
        <!-- Grows with the docked actor so the newest message lands above it. -->
        <div class="asta-dock-spacer" aria-hidden="true"></div>
      </div>
    </div>
    <!-- Outside the header so it can slide between the top and the composer. -->
    <div ref="person" class="asta-person">
      <div class="asta-activity" role="status">{{ actorLabel }}</div>
      <AstaActor v-if="asta.snapshot" :appearance="asta.snapshot.settings.appearance" :state="actorState" />
      <!-- The name is not shown for now; its entry to appearance settings stays for a later return. -->
      <button type="button" class="asta-name" hidden @click="editing = true">{{ asta.snapshot?.name || 'Asta' }}</button>
    </div>
    <header class="asta-header">
      <span v-if="asta.snapshot?.settings.enabled || asta.messages.length" ref="moreAnchor" class="asta-header-action">
        <UiIconButton icon="ellipsis" :label="$t('common.moreActions')" @click="moreMenu = !moreMenu" />
      </span>
    </header>
    <UiMenu :open="moreMenu" :anchor="moreAnchor" :items="menuItems" @close="moreMenu = false" @select="selectAction" />
    <AstaResetDialog :open="clearing" kind="context" @close="clearing = false" />
    <footer ref="footer" class="asta-footer">
      <div v-if="asta.error || asta.snapshot?.error" class="asta-error" role="alert">{{ asta.error || asta.snapshot?.error }}<button v-if="!asta.snapshot?.welcomed && !asta.snapshot?.context_reset_at && asta.snapshot?.settings.enabled && !asta.snapshot?.running" type="button" @click="astaApi('/welcome/retry', { method: 'POST' }).then(() => asta.load()).catch(error => asta.error = error.message)">{{ $t('asta.retryWelcome') }}</button></div>
      <div v-if="asta.snapshot && !asta.snapshot.settings.enabled" class="asta-enable"><UiDialogButton variant="primary" :disabled="asta.saving || asta.resetBusy" @click="asta.configure({ enabled: true })">{{ $t('asta.enable') }}</UiDialogButton></div>
      <AstaComposer v-else :key="asta.snapshot?.conversation_id" @resize="follow" />
    </footer>
    <AstaAppearanceEditor :open="editing" @close="editing = false" />
  </main>
</template>
