<script lang="ts">
// A fixed card is not replaced by merely passing over another marker.
let pinnedAnchor: HTMLElement | undefined;
</script>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue';
import { useUiStore } from '@/stores/ui';
import UiPopover from './UiPopover.vue';

const props = defineProps<{
  message?: string | null;
  label?: string;
  /** The caller already owns the notification, or validation happens on each keystroke. */
  silent?: boolean;
  retry?: () => void;
  dismiss?: () => void;
  dismissLabel?: string;
  busy?: boolean;
}>();
const ui = useUiStore();
const anchor = ref<HTMLButtonElement>();
const detail = ref<HTMLElement>();
const open = ref(false);
const pinned = ref(false);
const ticket = ref(0);
const visible = computed(
  () => !!props.message && !ui.toastQueue.some((item) => item.id === ticket.value)
);
// Mounting with a stored error restores the marker without replaying the notification.
watch(
  () => props.message,
  (message, previous) => {
    if (!message) {
      if (ticket.value) ui.dismissToast(ticket.value);
      ticket.value = 0;
    } else if (!props.silent) {
      if (!previous) ticket.value = ui.pushToast({ title: props.label, message, type: 'error' });
      else if (ticket.value) ui.updateToast(ticket.value, { message });
    }
  }
);
let timer: ReturnType<typeof setTimeout> | undefined;
function cancel() {
  clearTimeout(timer);
}
function close(restore = false) {
  cancel();
  open.value = false;
  if (restore && pinned.value) anchor.value?.focus({ preventScroll: true });
  if (pinned.value && (pinnedAnchor === anchor.value || !pinnedAnchor?.isConnected))
    pinnedAnchor = undefined;
  pinned.value = false;
}
function enter(event: PointerEvent) {
  cancel();
  if (event.pointerType === 'mouse' && !open.value && !pinnedAnchor) {
    timer = setTimeout(() => {
      if (visible.value && !pinnedAnchor) open.value = true;
    }, 250);
  }
}
function leave() {
  cancel();
  if (!pinned.value) timer = setTimeout(close, 300);
}
function toggle(event: MouseEvent) {
  if (pinned.value) return close(true);
  cancel();
  pinnedAnchor = anchor.value;
  pinned.value = open.value = true;
  if (event.detail === 0) void nextTick(() => detail.value?.focus({ preventScroll: true }));
}
watch(visible, (show) => {
  if (!show) close();
});
onBeforeUnmount(() => close());
</script>

<template>
  <button
    v-if="visible"
    ref="anchor"
    class="ui-error-indicator"
    type="button"
    :aria-label="[$t('common.errorDetails'), label].filter(Boolean).join(' ')"
    :aria-expanded="open"
    aria-haspopup="dialog"
    @pointerenter="enter"
    @pointerleave="leave"
    @click.stop.prevent="toggle"
  >
    <svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true">
      <path
        fill="currentColor"
        d="M10.25 3.7a2 2 0 0 1 3.5 0l8.1 14.1a2 2 0 0 1-1.75 3H3.9a2 2 0 0 1-1.75-3Z"
      />
      <path
        stroke="var(--on-accent)"
        stroke-width="2.2"
        stroke-linecap="round"
        d="M12 8.5v5M12 17v.1"
      />
    </svg>
  </button>
  <UiPopover
    :open="open"
    :anchor="anchor"
    lateral
    role="dialog"
    :min-width="300"
    :label="label || $t('common.errorDetails')"
    :padding="0"
    @close="close"
  >
    <div
      ref="detail"
      class="ui-error-detail"
      tabindex="-1"
      @pointerenter="cancel"
      @pointerleave="leave"
    >
      <strong v-if="label">{{ label }}</strong>
      <div class="ui-error-message">{{ message }}</div>
      <button
        v-if="retry"
        type="button"
        :disabled="busy"
        @click="
          close(true);
          retry();
        "
      >
        {{ $t('common.retry') }}
      </button>
      <button v-else-if="dismiss && dismissLabel" type="button" :disabled="busy" @click="dismiss()">
        {{ dismissLabel }}
      </button>
    </div>
  </UiPopover>
</template>

<style scoped>
button.ui-error-indicator {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  vertical-align: middle;
  flex: none;
  width: 20px;
  height: 20px;
  margin: -2px 0 -2px 4px;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--state-danger);
  cursor: pointer;
}
.ui-error-indicator:focus-visible {
  outline: 2px solid var(--text-secondary);
}
.ui-error-detail {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  min-height: 0;
  padding: 12px 14px;
  gap: 8px;
  overflow-wrap: anywhere;
  white-space: normal;
  line-height: 19px;
  outline: none;
}
.ui-error-detail strong {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.ui-error-message {
  white-space: pre-wrap;
  user-select: text;
  cursor: text;
  overflow-y: auto;
  overscroll-behavior: contain;
  scrollbar-width: thin;
}
.ui-error-detail button {
  align-self: flex-end;
  height: 32px;
  flex: none;
  border: 0;
  background: var(--surface-soft);
  color: var(--text-primary);
  border-radius: 8px;
  padding: 0 12px;
  cursor: pointer;
}
.ui-error-detail button:hover {
  background: var(--hover-bg);
}
</style>
