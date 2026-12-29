<script setup lang="ts">
import { onBeforeUnmount, onBeforeUpdate, onMounted, onUpdated, ref } from 'vue';
import { vMarkdownHtml } from '@/utils/markdownHtml';
import { createStreamReveal } from '@/utils/streamReveal';
import {
  ASTA_EASE_OUT,
  freshArrival,
  motionEnabled,
  vAstaEnter,
  type AstaArrival
} from './astaMotion';

const props = defineProps<{
  html: string;
  activity?: string;
  streaming: boolean;
  arrival?: AstaArrival;
}>();
const bubble = ref<HTMLElement>();
const content = ref<HTMLElement>();
const status = ref<HTMLElement>();
const reveal = createStreamReveal();
let resize: Animation | undefined;
let before: { width: number; height: number } | undefined;
let shownLabel = '';
let wasStreaming = false;

onMounted(() => {
  shownLabel = props.activity ?? '';
  wasStreaming = props.streaming;
  const text = content.value;
  if (!text) return;
  if (props.streaming && freshArrival(props.arrival)) {
    reveal.update(document.createElement('div'), false);
    reveal.update(text, true);
  } else reveal.update(text, false);
});

onBeforeUpdate(() => {
  const element = bubble.value;
  if (
    !element ||
    !motionEnabled() ||
    !(shownLabel || props.activity || props.streaming || wasStreaming)
  )
    return;
  before = { width: element.offsetWidth, height: element.offsetHeight };
});

onUpdated(() => {
  const from = before;
  before = undefined;
  const handoff = !!shownLabel && !props.activity;
  const labelChanged = !!props.activity && shownLabel !== props.activity;
  const animateText = props.streaming || wasStreaming || handoff;
  shownLabel = props.activity ?? '';
  wasStreaming = props.streaming;
  const element = bubble.value;
  const text = content.value;
  if (!element || !text) return;

  resize?.cancel();
  const body = status.value ?? text;
  body.style.removeProperty('width');
  if (handoff && from && props.streaming)
    element.style.setProperty('--asta-reply-min-width', `${from.width}px`);
  if (!props.streaming) element.style.removeProperty('--asta-reply-min-width');

  if (from && motionEnabled()) {
    const width = element.offsetWidth;
    const height = element.offsetHeight;
    if (from.width !== width || from.height !== height) {
      body.style.width = `${body.getBoundingClientRect().width}px`;
      const animation = element.animate(
        [
          { width: `${from.width}px`, height: `${from.height}px`, overflow: 'clip' },
          { width: `${width}px`, height: `${height}px`, overflow: 'clip' }
        ],
        { duration: 150, easing: ASTA_EASE_OUT }
      );
      resize = animation;
      animation.onfinish = () => {
        if (resize === animation) body.style.removeProperty('width');
      };
    }
    if (labelChanged)
      status.value?.animate([{ opacity: 0.55 }, { opacity: 1 }], {
        duration: 130,
        easing: 'ease-out'
      });
  }
  reveal.update(text, !props.activity && animateText && motionEnabled());
});

onBeforeUnmount(() => {
  resize?.cancel();
  reveal.dispose();
});
</script>

<template>
  <div
    ref="bubble"
    v-asta-enter="{ arrival, part: 'bubble' }"
    class="asta-bubble message-text"
    :data-phase="activity ? 'activity' : 'content'"
  >
    <div v-if="activity" ref="status" class="asta-activity-text" role="status">{{ activity }}</div>
    <div v-show="!activity" ref="content" class="asta-bubble-content" v-markdown-html="html" />
  </div>
</template>
