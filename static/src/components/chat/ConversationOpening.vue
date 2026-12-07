<template>
  <div
    class="conversation-opening conversation-opening--content"
    :role="failed ? undefined : 'status'"
    :aria-label="failed ? undefined : $t('appCore.openingConversation')"
  >
    <template v-if="failed">
      <p role="alert">{{ $t('appCore.conversationOpenFailed') }}</p>
      <button type="button" class="conversation-opening__retry" @click="retry">
        {{ $t('common.retry') }}
      </button>
    </template>
    <template v-else>
      <div class="conversation-opening__visual" aria-hidden="true">
        <div ref="shadow" class="conversation-opening__shadow"></div>
        <div ref="avatar" class="conversation-opening__avatar">
          <svg ref="outline" class="conversation-opening__outline" viewBox="0 0 200 200">
            <path ref="frame" :d="avatarOutline" class="conversation-opening__frame" />
          </svg>
          <svg ref="eyes" class="conversation-opening__eyes" viewBox="0 0 200 200">
            <path d="M84 85v22 M116 85v22" class="conversation-opening__eye" />
          </svg>
        </div>
      </div>
    </template>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { browserLocation } from '@/utils/browserLocation';
import { isViewVisible, onViewVisibilityChange } from '@/app/methods/ui/viewVisibility';
import { useConversationTabsStore } from '@/stores/conversationTabs';
import { avatarOutline, createCompositedOpeningMotion } from './conversationOpeningMotion';

defineProps<{ failed?: boolean }>();
const tabs = useConversationTabsStore();
const motionReady = computed(() => !tabs.enabled || !!tabs.viewKey);
const viewVisible = ref(isViewVisible());
const avatar = ref<HTMLElement>();
const outline = ref<SVGSVGElement>();
const eyes = ref<SVGSVGElement>();
const shadow = ref<HTMLElement>();
const frame = ref<SVGPathElement>();
const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');
let removeVisibilityListener: (() => void) | undefined;
let animations: Animation[] = [];

function cancelPlayback() {
  for (const animation of animations) animation.cancel();
  animations = [];
}

function updatePlayback() {
  if (
    !motionReady.value ||
    reducedMotion.matches ||
    !avatar.value ||
    !outline.value ||
    !eyes.value ||
    !shadow.value ||
    !frame.value
  ) {
    cancelPlayback();
    return;
  }
  if (animations.length === 0) {
    animations = createCompositedOpeningMotion(
      avatar.value,
      outline.value,
      eyes.value,
      shadow.value,
      frame.value
    );
  }
  const playing = viewVisible.value && !document.hidden;
  const [first] = animations;
  if (first.playState === (playing ? 'running' : 'paused')) return;
  const position = Number(first.currentTime ?? 0);
  const startTime = Number(document.timeline.currentTime ?? 0) - position;
  for (const animation of animations) {
    if (playing) {
      animation.startTime = startTime;
    } else {
      animation.pause();
      animation.currentTime = position;
    }
  }
}

function retry() {
  browserLocation.reload();
}

watch([motionReady, viewVisible, avatar], updatePlayback, { flush: 'post' });
onMounted(() => {
  removeVisibilityListener = onViewVisibilityChange((visible) => {
    viewVisible.value = visible;
  });
  viewVisible.value = isViewVisible();
  document.addEventListener('visibilitychange', updatePlayback);
  reducedMotion.addEventListener('change', updatePlayback);
  updatePlayback();
});

onBeforeUnmount(() => {
  removeVisibilityListener?.();
  document.removeEventListener('visibilitychange', updatePlayback);
  reducedMotion.removeEventListener('change', updatePlayback);
  cancelPlayback();
});
</script>

<style scoped lang="scss">
.conversation-opening--content {
  z-index: 60;
  background: var(--chat-surface-color);
  pointer-events: auto;
}

.conversation-opening__visual {
  position: relative;
}

.conversation-opening__avatar {
  position: absolute;
  top: 35%;
  left: 25%;
  width: 50%;
  aspect-ratio: 1;
}

.conversation-opening__avatar svg {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
}

.conversation-opening__eyes {
  transform-origin: 50% 48%;
}

.conversation-opening__shadow {
  position: absolute;
  top: 91.67%;
  left: 33.5%;
  width: 33%;
  height: 4.67%;
  border-radius: 50%;
  background: currentColor;
  opacity: 0.13;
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

  &:hover {
    background: var(--hover-bg);
  }

  &:focus-visible {
    outline: 2px solid var(--border-strong);
    outline-offset: 2px;
  }
}
</style>
