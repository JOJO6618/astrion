<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useComputerStore } from '@/stores/computerUse';
import UiNotice from '@/components/ui/UiNotice.vue';
import UiIconButton from '@/components/ui/UiIconButton.vue';
import UiIcon from '@/components/ui/UiIcon.vue';
import ComputerPanel from './ComputerPanel.vue';
import { usePreview } from './usePreview';

const props = defineProps<{
  workspace?: string | null;
  conversation?: string | null;
  remote?: boolean;
  asta?: boolean;
}>();
const store = useComputerStore();
const pointer = ref<HTMLElement>();
const { frame, source, stopped } = usePreview(pointer);
const open = ref(false);
// Positions and dimensions always refer to the live image. Reserve the
// expanded surround even while collapsed so hovering never shifts the image.
const rim = 6;
const titleHeight = 38;
const margin = 8 + rim;
const topMargin = 8 + titleHeight;
const x = ref(24),
  y = ref(76),
  width = ref(330);
const show = computed(() => store.canPreview && store.info.pip);
const picture = computed(() => (source.value === store.info.current ? frame.value : ''));
const showStopped = computed(() => stopped.value && source.value === store.info.current);
const ratio = computed(() => {
  const b = store.target?.bounds;
  return b?.width && b.height ? b.width / b.height : 1.6;
});
let dragged = false;
function place(requested = width.value) {
  const max = Math.max(
    1,
    Math.min(innerWidth - 2 * margin, (innerHeight - topMargin - margin) * ratio.value)
  );
  width.value = Math.min(max, Math.max(190, requested));
  x.value = Math.max(margin, Math.min(x.value, innerWidth - width.value - margin));
  y.value = Math.max(
    topMargin,
    Math.min(y.value, innerHeight - width.value / ratio.value - margin)
  );
}
function fit() {
  place();
}
function start(event: PointerEvent, resize = false) {
  if (event.button !== 0 || !event.isPrimary) return;
  const el = event.currentTarget as HTMLElement;
  if (el.tagName !== 'BUTTON' && (event.target as HTMLElement).closest('button')) return;
  const ox = x.value,
    oy = y.value,
    ow = width.value;
  dragged = false;
  el.setPointerCapture(event.pointerId);
  el.onpointermove = (e) => {
    const dx = e.clientX - event.clientX,
      dy = e.clientY - event.clientY;
    if (!dragged && Math.hypot(dx, dy) < 3) return;
    dragged = true;
    if (resize) {
      const r = ratio.value;
      const delta = (dx + dy / r) / (1 + 1 / (r * r));
      place(Math.min(ow + delta, innerWidth - ox - margin, (innerHeight - oy - margin) * r));
    } else {
      x.value = ox + dx;
      y.value = oy + dy;
      place();
    }
  };
  el.onlostpointercapture = () => {
    el.onpointermove = null;
  };
}
function zoom(event: MouseEvent) {
  if (!dragged || !event.detail) place(width.value > 400 ? 330 : Math.round(innerWidth * 0.62));
  dragged = false;
}
watch(
  () => [props.workspace, props.conversation, props.remote],
  () => {
    open.value = false;
    void store.bind(props.workspace || '', props.conversation || '', !!props.remote);
  },
  { immediate: true }
);
watch([show, ratio], fit);
onMounted(() => window.addEventListener('resize', fit));
onBeforeUnmount(() => {
  window.removeEventListener('resize', fit);
  if (window.astrionComputer) void store.bind('', '', false);
});
</script>
<template>
  <UiNotice :message="store.error" />
  <UiNotice :message="store.summaryError" />
  <div v-if="asta && store.showPanel" class="cu-asta">
    <UiIconButton icon="computer-use" :label="$t('computer.title')" @click="open = !open" />
    <ComputerPanel v-if="open" />
  </div>
  <Teleport to="body">
    <aside
      v-if="show && store.target"
      class="cu-pip"
      :class="{ 'cu-loading': !picture && !showStopped }"
      :style="{
        left: x + 'px',
        top: y + 'px',
        width: width + 'px',
        height: width / ratio + 'px',
        '--cu-rim': rim + 'px',
        '--cu-title': titleHeight + 'px'
      }"
      :aria-label="
        store.info.desktop
          ? $t('computer.displayName', { number: store.info.displayNumber })
          : store.target.title || store.target.app
      "
      @dragover.prevent
      @drop.prevent
      @paste.prevent
      @wheel.prevent
      @contextmenu.prevent
    >
      <button
        type="button"
        :aria-label="$t('computer.zoom')"
        class="cu-picture"
        @pointerdown="start($event)"
        @click="zoom"
      >
        <img v-if="picture" :src="picture" alt="" draggable="false" />
        <span v-else-if="showStopped" class="cu-stopped" role="status">{{
          $t('computer.stopped')
        }}</span>
        <span :key="store.target.window_ref" ref="pointer" class="cu-pointer" aria-hidden="true">
          <svg viewBox="0 0 28 28">
            <path
              d="M2.35 5.65C1.17 2.68 2.74 1.35 5.6 1.96L22.3 5.54C25.59 6.24 26.24 8.51 23.45 10.53L18.5 14.14C16.84 15.34 16.25 16.67 15.8 18.4L14.47 23.22C13.6 26.48 11.1 26.48 9.68 23.41Z"
            />
          </svg>
        </span>
      </button>
      <div class="cu-surround" @pointerdown="start($event)">
        <header class="cu-controls">
          <strong>{{
            store.info.desktopBusy
              ? $t('computer.desktopBusy')
              : store.info.desktop
                ? $t('computer.displayName', { number: store.info.displayNumber })
                : store.target.title || store.target.app
          }}</strong>
          <button
            class="cu-take"
            type="button"
            :disabled="store.target.taken && store.busy"
            @click="
              store.act(store.target.taken ? 'giveBack' : 'takeover', {
                ref: store.target.window_ref
              })
            "
          >
            {{ $t(store.target.taken ? 'computer.give' : 'computer.take') }}
          </button>
          <button
            class="cu-close"
            type="button"
            :aria-label="$t('computer.hide')"
            @click="store.act('pip', { value: false })"
          >
            <UiIcon name="x" />
          </button>
        </header>
      </div>
      <button
        type="button"
        class="cu-grip"
        :aria-label="$t('computer.resize')"
        @pointerdown="start($event, true)"
        @keydown.right.prevent="place(width + 16)"
        @keydown.up.prevent="place(width - 16)"
        @keydown.left.prevent="place(width - 16)"
        @keydown.down.prevent="place(width + 16)"
        @click="!$event.detail && zoom($event)"
      />
    </aside>
  </Teleport>
</template>
