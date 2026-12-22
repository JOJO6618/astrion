<template>
  <section class="compression-row" @keydown.esc.stop="collapse">
    <button
      ref="trigger"
      class="compression-line"
      :class="{ entering }"
      :aria-expanded="open"
      :aria-controls="regionId"
      @click.stop="toggle"
    >
      <span class="caption" aria-live="polite">
        <svg class="status-icon" viewBox="0 0 20 20" aria-hidden="true">
          <path v-if="done" :class="{ checked: justFinished }" d="m3.5 10 4 4 9-9" />
          <g v-else-if="waiting">
            <circle cx="10" cy="10" r="8" />
            <path d="M10 5v5l3 2" />
          </g>
          <path
            v-else-if="preview?.retry_waiting"
            class="retry"
            d="M3 3v5h5M3.3 8a7 7 0 1 1 1.4 6.7"
          />
          <g v-else class="compress">
            <path d="M4 3h12" />
            <path d="M2 10h16" />
            <path d="M4 17h12" />
          </g>
        </svg>
        <span :key="label" :class="{ arrived: justFinished }">{{ $t(label) }}</span>
        <span v-if="!done && preview?.retry" class="attempt"
          >{{ preview.retry }}/{{ preview.max_retries }}</span
        >
        <svg class="arrow" viewBox="0 0 24 24" aria-hidden="true"><path d="m6 9 6 6 6-6" /></svg>
      </span>
    </button>
    <div
      :id="regionId"
      class="fold"
      :inert="!open"
      :class="{ open }"
      @transitionend.self="finishFold"
    >
      <div class="clip">
        <div v-if="renderBody" class="detail">
          <div
            ref="reader"
            class="reader"
            role="region"
            :aria-label="$t(label)"
            tabindex="0"
            @scroll="onScroll"
          >
            <div ref="content">
              <span v-if="!done && !text">{{
                $t(
                  waiting
                    ? 'chat.compressionWaitingDetail'
                    : preview?.retry_waiting
                      ? 'chat.compressionRetryDetail'
                      : 'chat.compressionPending'
                )
              }}</span>
              <MarkdownRenderer :content="text" :is-streaming="!done && open" :enable-ui="false" />
            </div>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue';
import MarkdownRenderer from './MarkdownRenderer.vue';
import { summaryText, type CompressionPreview, type CompressionReader } from './compressionDisplay';

const props = defineProps<{
  message: { id: string; content: string; preview?: CompressionPreview };
  readers: Map<string, CompressionReader>;
}>();
const emit = defineEmits<{ toggle: [element: HTMLElement, id: string, open: boolean] }>();
const id = props.message.id;
const regionId = `compression-${id}`;
const trigger = ref<HTMLButtonElement>();
const reader = ref<HTMLDivElement>();
const content = ref<HTMLDivElement>();
const preview = computed(() => props.message.preview);
const done = computed(() => !preview.value || !!preview.value.done);
const waiting = computed(() => preview.value?.stage === 'waiting_for_tools');
const label = computed(() => {
  if (done.value) return 'chat.briefCompression';
  if (waiting.value) return 'chat.compressionWaiting';
  if (preview.value?.retry_waiting) return 'chat.compressionRetry';
  return preview.value?.retry ? 'chat.compressionRetryRunning' : 'chat.compressionRunning';
});
const text = computed(() => preview.value?.text ?? summaryText(props.message));
const justFinished = ref(false);
const entering =
  !done.value && !document.hidden && !props.readers.has(id) && !!preview.value?.enter;
// The virtualizer may remount the row at a different index after a snapshot.
// Keep only reading state outside the row, never a copy of the summary.
const saved = props.readers.get(id) ?? { open: false, top: 0, follow: !done.value };
if (entering) props.readers.set(id, saved);
const open = ref(saved.open);
const renderBody = ref(open.value);
let observer: ResizeObserver | undefined;
let restorePending = open.value;

function syncReader() {
  const el = reader.value;
  if (!el || !open.value) return;
  if (saved.follow) el.scrollTop = el.scrollHeight;
  else if (restorePending) el.scrollTop = saved.top;
  restorePending = false;
}
function onScroll() {
  const el = reader.value;
  if (!el || !open.value) return;
  saved.top = el.scrollTop;
  saved.follow = el.scrollHeight - el.clientHeight - el.scrollTop <= 6;
}
watch(
  content,
  (node) => {
    observer?.disconnect();
    if (!node) return;
    observer = new ResizeObserver(syncReader);
    observer.observe(node);
    syncReader();
  },
  { flush: 'post' }
);
watch(
  () => preview.value?.retry,
  (attempt) => {
    if (attempt) {
      saved.follow = true;
      saved.top = 0;
    }
  }
);
watch(done, (finished) => {
  justFinished.value = finished && !document.hidden;
  if (finished && !open.value) {
    saved.follow = false;
    saved.top = 0;
  }
});
onBeforeUnmount(() => observer?.disconnect());

function toggle() {
  const button = trigger.value;
  if (!button) return;
  emit('toggle', button, id, !open.value);
  saved.open = open.value = !open.value;
  props.readers.set(id, saved);
  if (open.value) {
    renderBody.value = true;
    restorePending = true;
    void nextTick(syncReader);
  } else if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
    renderBody.value = false;
  }
}
function collapse() {
  if (!open.value) return;
  trigger.value?.focus({ preventScroll: true });
  toggle();
}
function finishFold(event: TransitionEvent) {
  if (!open.value && event.propertyName === 'grid-template-rows') renderBody.value = false;
}
</script>

<style scoped lang="scss">
.compression-row {
  width: 100%;
  min-width: 0;
  color: var(--text-secondary);
  font-family:
    -apple-system, BlinkMacSystemFont, 'SF Pro Text', 'PingFang SC', 'Microsoft YaHei', sans-serif;
}
.compression-line {
  display: flex;
  align-items: center;
  gap: 14px;
  width: 100%;
  height: 32px;
  padding: 0;
  appearance: none;
  border: 0;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  transition: color 120ms;
  &::before,
  &::after {
    content: '';
    height: 1px;
    flex: 1;
    background: var(--border-default);
    transition: background-color 140ms;
  }
  &:hover {
    color: var(--text-primary);
  }
  &:hover::before,
  &:hover::after {
    background: var(--border-strong);
  }
  &:focus-visible {
    outline: 2px solid var(--border-strong);
    outline-offset: 2px;
  }
  &[aria-expanded='true'] .arrow {
    transform: rotate(180deg);
  }
}
.caption {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
  height: 32px;
  font-size: calc(12.5px * var(--conversation-font-scale, 1));
  letter-spacing: 0.04em;
  white-space: nowrap;
  > span:first-of-type {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  svg {
    flex: none;
    width: 15px;
    height: 15px;
    fill: none;
    stroke: currentColor;
    stroke-linecap: round;
    stroke-linejoin: round;
    stroke-width: 1.7;
  }
  .arrow {
    width: 14px;
    height: 14px;
    transition: transform 180ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }
}
.attempt {
  font-variant-numeric: tabular-nums;
  letter-spacing: normal;
}
.fold {
  display: grid;
  grid-template-rows: 0fr;
  opacity: 0;
  transform: translateY(-4px);
  transition:
    grid-template-rows 150ms ease,
    opacity 120ms,
    transform 150ms ease;
  &.open {
    grid-template-rows: 1fr;
    opacity: 1;
    transform: none;
    transition-duration: 210ms, 160ms, 210ms;
    transition-timing-function: cubic-bezier(0.2, 0.8, 0.2, 1);
  }
}
.clip {
  min-height: 0;
  overflow: hidden;
}
.detail {
  margin: 10px 3% 6px;
  padding-left: 16px;
  border-left: 2px solid var(--border-default);
}
.reader {
  max-height: clamp(112px, 35dvh, 320px);
  overflow: auto;
  overflow-anchor: none;
  overscroll-behavior: contain;
  scrollbar-width: thin;
  scrollbar-color: var(--border-strong) transparent;
  padding-right: 14px;
  font-size: calc(14px * var(--conversation-font-scale, 1));
  line-height: 1.72;
  overflow-wrap: anywhere;
}
@media (prefers-reduced-motion: no-preference) {
  .entering::before,
  .entering::after {
    animation: extend 220ms cubic-bezier(0.2, 0.8, 0.2, 1);
    transform-origin: right;
  }
  .entering::after {
    transform-origin: left;
  }
  .entering .caption {
    animation: arrive 160ms ease-out;
  }
  .compress path:first-child,
  .compress path:last-child {
    animation: squeeze 1.4s ease-in-out infinite;
  }
  .compress path:first-child {
    --offset: 4px;
  }
  .compress path:last-child {
    --offset: -4px;
  }
  .retry {
    transform-origin: center;
    animation: retry-turn 1.6s linear infinite;
  }
  .checked {
    stroke-dasharray: 20;
    animation: check 260ms ease-out;
  }
  .arrived {
    animation: arrive 150ms ease-out;
  }
}
@keyframes extend {
  from {
    transform: scaleX(0.1);
    opacity: 0;
  }
}
@keyframes squeeze {
  0%,
  12%,
  100% {
    transform: translateY(0);
    opacity: 0.65;
  }
  47%,
  57% {
    transform: translateY(var(--offset));
    opacity: 1;
  }
}
@keyframes retry-turn {
  to {
    transform: rotate(-360deg);
  }
}
@keyframes check {
  from {
    stroke-dashoffset: 20;
  }
  to {
    stroke-dashoffset: 0;
  }
}
@keyframes arrive {
  from {
    opacity: 0;
    transform: translateY(-3px);
  }
}
@media (prefers-reduced-motion: reduce) {
  .compression-line,
  .compression-line::before,
  .compression-line::after,
  .caption .arrow,
  .fold {
    transition: none;
  }
}
</style>
