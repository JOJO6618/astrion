<template>
  <div class="conversation-opening conversation-opening--content">
    <template v-if="failed">
      <p role="alert">{{ $t('appCore.conversationOpenFailed') }}</p>
      <button type="button" class="conversation-opening__retry" @click="retry">
        {{ $t('common.retry') }}
      </button>
    </template>
    <template v-else>
      <svg width="64" height="48" viewBox="0 60 400 300" aria-hidden="true">
        <ellipse
          ref="shadow"
          cx="200"
          cy="342"
          rx="66"
          ry="7"
          fill="currentColor"
          fill-opacity="0.13"
        />
        <path
          ref="frame"
          :d="avatarOutline"
          transform="translate(100 165)"
          class="conversation-opening__frame"
        />
        <path ref="leftEye" d="M184 250v22" class="conversation-opening__eye" />
        <path ref="rightEye" d="M216 250v22" class="conversation-opening__eye" />
      </svg>
      <p role="status">{{ $t('appCore.openingConversation') }}</p>
    </template>
  </div>
</template>

<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { isViewVisible, onViewVisibilityChange } from '@/app/methods/ui/viewVisibility';
import { useConversationTabsStore } from '@/stores/conversationTabs';
import { avatarOutline, createOpeningMotion } from './conversationOpeningMotion';

const props = defineProps<{ failed?: boolean }>();
const tabs = useConversationTabsStore();
const frame = ref<SVGPathElement>();
const leftEye = ref<SVGPathElement>();
const rightEye = ref<SVGPathElement>();
const shadow = ref<SVGEllipseElement>();
const motionPreference = window.matchMedia('(prefers-reduced-motion: reduce)');
let reducesMotion = motionPreference.matches;
let removeVisibilityListener: (() => void) | undefined;
let draw: ReturnType<typeof createOpeningMotion> | undefined;
let request = 0;
let previousFrame: number | undefined;
let elapsed = 0;

function canPlay() {
  return (
    !props.failed &&
    !reducesMotion &&
    !document.hidden &&
    isViewVisible() &&
    (!tabs.enabled || !!tabs.viewKey)
  );
}

function tick(now: number) {
  request = 0;
  if (!canPlay() || !frame.value || !leftEye.value || !rightEye.value || !shadow.value) return;
  draw ??= createOpeningMotion(frame.value, leftEye.value, rightEye.value, shadow.value);
  if (previousFrame === undefined) frame.value.removeAttribute('transform');
  else elapsed += Math.min(now - previousFrame, 50);
  previousFrame = now;
  draw(elapsed);
  request = window.requestAnimationFrame(tick);
}

function updatePlayback() {
  if (!canPlay()) {
    window.cancelAnimationFrame(request);
    request = 0;
    previousFrame = undefined;
  } else if (!request) {
    request = window.requestAnimationFrame(tick);
  }
}

function onMotionPreferenceChange(event: MediaQueryListEvent) {
  reducesMotion = event.matches;
  updatePlayback();
  if (!reducesMotion) return;
  frame.value?.setAttribute('d', avatarOutline);
  frame.value?.setAttribute('transform', 'translate(100 165)');
  leftEye.value?.setAttribute('d', 'M184 250v22');
  rightEye.value?.setAttribute('d', 'M216 250v22');
  shadow.value?.setAttribute('rx', '66');
  shadow.value?.setAttribute('ry', '7');
  shadow.value?.setAttribute('fill-opacity', '0.13');
}

function retry() {
  window.location.reload();
}

onMounted(() => {
  removeVisibilityListener = onViewVisibilityChange(updatePlayback);
  document.addEventListener('visibilitychange', updatePlayback);
  motionPreference.addEventListener('change', onMotionPreferenceChange);
  updatePlayback();
});
watch(() => [tabs.enabled, tabs.viewKey], updatePlayback, { flush: 'post' });
watch(
  () => props.failed,
  () => {
    draw = undefined;
    elapsed = 0;
    updatePlayback();
  },
  { flush: 'post' }
);
onBeforeUnmount(() => {
  window.cancelAnimationFrame(request);
  removeVisibilityListener?.();
  document.removeEventListener('visibilitychange', updatePlayback);
  motionPreference.removeEventListener('change', onMotionPreferenceChange);
});
</script>

<style scoped lang="scss">
.conversation-opening--content {
  z-index: 1;
  background: var(--chat-surface-color);
}

.conversation-opening__retry {
  height: 32px;
  padding-inline: 12px;
  border: 0;
  border-radius: 8px;
  background: var(--surface-soft);
  color: var(--text-primary);
  font: inherit;
  cursor: pointer;
  pointer-events: auto;

  &:hover {
    background: var(--hover-bg);
  }

  &:focus-visible {
    outline: 2px solid var(--border-strong);
    outline-offset: 2px;
  }
}
</style>
