<template>
  <Transition
    name="composer-approval-motion"
    appear
    @before-enter="startPanelTransition"
    @before-leave="startPanelTransition"
    @after-enter="finishPanelTransition"
    @after-leave="finishPanelTransition"
    @enter-cancelled="finishPanelTransition"
    @leave-cancelled="finishPanelTransition"
  >
    <div v-if="panelVisible" ref="panelRoot" class="composer-approval-dock">
      <section v-if="passwordPrompt" class="vault-prompt" aria-live="polite">
        <strong>{{
          $t(passwordPrompt.update ? 'browser.vaultUpdatePrompt' : 'browser.vaultSavePrompt')
        }}</strong>
        <div>{{ $t('browser.vaultSite') }}: {{ passwordPrompt.origin }}</div>
        <div>{{ $t('browser.vaultAccount') }}: {{ passwordPrompt.username }}</div>
        <div class="vault-prompt__actions">
          <button
            type="button"
            :disabled="passwordBusy"
            @click="$emit('password-decision', 'dismiss')"
          >
            {{ $t('browser.vaultNotNow') }}
          </button>
          <button
            type="button"
            class="vault-prompt__accept"
            :disabled="passwordBusy"
            @click="$emit('password-decision', 'accept')"
          >
            {{ $t(passwordPrompt.update ? 'browser.vaultUpdate' : 'browser.vaultSave') }}
          </button>
        </div>
      </section>
      <ToolApprovalPanel
        v-else
        :key="displayApplication?.id || 'tools'"
        :application="displayApplication"
        :approvals="displayApprovals"
        :deciding-approval-ids="decidingApprovalIds"
        :review-records="displayRecords"
        @decide-application="$emit('decide-application', $event)"
        @close="$emit('collapse')"
        @approve="(id, remember) => $emit('approve', id, remember)"
        @reject="$emit('reject', $event)"
      />
    </div>
  </Transition>
</template>

<script setup lang="ts">
import { computed, ref, shallowRef, watch, onBeforeUnmount } from 'vue';
import ToolApprovalPanel from '@/components/panels/ToolApprovalPanel.vue';
import type { ApplicationDecision, ApplicationPrompt } from '../computer-use/useComputerApproval';
import type { ToolApproval, ApprovalReviewRecord } from './approvalModel';

const props = defineProps<{
  passwordPrompt?: { id: string; origin: string; username: string; update: boolean } | null;
  passwordBusy?: boolean;
  application?: ApplicationPrompt | null;
  visible: boolean;
  collapsed: boolean;
  approvals: ToolApproval[];
  decidingApprovalIds?: string[];
  reviewRecords?: ApprovalReviewRecord[];
}>();
const emit = defineEmits<{
  (event: 'password-decision', decision: 'accept' | 'dismiss'): void;
  (event: 'layout-change'): void;
  (event: 'transitioning', active: boolean): void;
  (event: 'collapse'): void;
  (event: 'decide-application', decision: ApplicationDecision): void;
  (event: 'approve', approvalId: string, rememberSite?: boolean): void;
  (event: 'reject', approvalId: string): void;
}>();
const panelVisible = computed(() => props.visible && !props.collapsed);
const panelTransitioning = ref(false);
// Keep the last live content intact until the leaving DOM is removed.
const displayApplication = shallowRef<ApplicationPrompt | null>(null);
const displayApprovals = shallowRef<ToolApproval[]>([]);
const displayRecords = shallowRef<ApprovalReviewRecord[]>([]);
watch(
  () => [panelVisible.value, props.application, props.approvals, props.reviewRecords] as const,
  () => {
    if (!panelVisible.value) return;
    displayApplication.value = props.application ? { ...props.application } : null;
    displayApprovals.value = props.approvals.map((item) => ({ ...item }));
    displayRecords.value = (props.reviewRecords || []).map((record) => ({ ...record }));
  },
  { immediate: true, deep: true }
);
const transitioningPanels = new Set<Element>();
function startPanelTransition(element: Element) {
  transitioningPanels.add(element);
  panelTransitioning.value = true;
  if (element instanceof HTMLElement) element.inert = !panelVisible.value;
  emit('transitioning', true);
  notifyLayout();
}
function finishPanelTransition(element: Element) {
  transitioningPanels.delete(element);
  panelTransitioning.value = transitioningPanels.size > 0;
  emit('transitioning', panelTransitioning.value);
  notifyLayout();
}
function notifyLayout() {
  emit('layout-change');
}
const panelRoot = ref<HTMLElement | null>(null);
let observer: ResizeObserver | null = null;
watch(
  [panelRoot],
  (nodes) => {
    observer?.disconnect();
    if (typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver(notifyLayout);
      nodes.forEach((node) => node && observer?.observe(node));
    }
    notifyLayout();
  },
  { flush: 'post' }
);
onBeforeUnmount(() => observer?.disconnect());
</script>

<style scoped>
.vault-prompt {
  padding: 16px;
  border: 1px solid var(--border-default);
  border-radius: 9px 9px 0 0;
  background: var(--group-card-bg);
  color: var(--text-primary);
  font-size: 13px;
}
.vault-prompt > div:not(.vault-prompt__actions) {
  height: 22px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.vault-prompt strong {
  display: block;
  margin-bottom: 12px;
}
.vault-prompt div + div {
  margin-top: 6px;
}
.vault-prompt__actions {
  display: flex;
  gap: 8px;
  justify-content: flex-end;
  padding-top: 10px;
}
.vault-prompt__actions button {
  height: 32px;
  border: 0;
  border-radius: 8px;
  padding: 7px 12px;
  background: var(--group-card-control);
  color: var(--text-primary);
  cursor: pointer;
}
.vault-prompt__actions .vault-prompt__accept {
  background: var(--text-primary);
  color: var(--surface-base);
}
.composer-approval-dock {
  position: absolute;
  left: 5%;
  width: 90%;
  max-width: 90%;
  bottom: calc(100% - 1px);
  z-index: 1;
  pointer-events: auto;
}
.composer-approval-motion-enter-active,
.composer-approval-motion-leave-active {
  transition:
    transform 300ms cubic-bezier(0.25, 0.8, 0.25, 1),
    clip-path 300ms cubic-bezier(0.25, 0.8, 0.25, 1);
  transform-origin: bottom center;
  will-change: transform, clip-path;
}
.composer-approval-motion-enter-from,
.composer-approval-motion-leave-to {
  transform: translateY(100%);
  clip-path: inset(0 0 100% 0 round 9px 9px 0 0);
}
.composer-approval-motion-enter-to,
.composer-approval-motion-leave-from {
  transform: translateY(0);
  clip-path: inset(0 0 0 0 round 9px 9px 0 0);
}
.composer-approval-motion-leave-active {
  pointer-events: none;
}
@media (prefers-reduced-motion: reduce) {
  .composer-approval-motion-enter-active,
  .composer-approval-motion-leave-active {
    transition-duration: 1ms;
  }
}
</style>
