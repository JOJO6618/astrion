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
      <ToolApprovalPanel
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
  application?: ApplicationPrompt | null;
  visible: boolean;
  collapsed: boolean;
  approvals: ToolApproval[];
  decidingApprovalIds?: string[];
  reviewRecords?: ApprovalReviewRecord[];
}>();
const emit = defineEmits<{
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
