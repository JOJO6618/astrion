<template>
  <Teleport to="body">
    <Transition name="lightbox-fade">
      <div
        v-if="preview"
        class="image-lightbox"
        role="dialog"
        aria-modal="true"
        :aria-label="preview.name || $t('overlay.imagePreview')"
        @click.self="close"
      >
        <CloseButton
          variant="bare"
          class="image-lightbox__close"
          :label="$t('overlay.closePreview')"
          @click="close"
        />
        <div class="image-lightbox__stage" @click.self="close">
          <img
            class="image-lightbox__img"
            :style="{ transform: `translate(${x}px,${y}px) scale(${zoom})` }"
            @wheel.prevent="scale(zoom - $event.deltaY / 500)"
            @dblclick="scale(zoom === 1 ? 2 : 1)"
            @pointerdown="begin"
            @pointermove="move"
            @pointerup="end"
            @pointercancel="drag = undefined"
            :src="preview.url"
            :alt="preview.name || $t('overlay.imagePreview')"
            draggable="false"
          />
          <UiFileName v-if="preview.name" class="image-lightbox__caption" :name="preview.name" />
        </div>
        <template v-if="preview.gallery && preview.gallery.length > 1">
          <button
            v-if="preview.index"
            class="step back"
            :aria-label="$t('overlay.mediaPrevious')"
            @click="step(-1)"
          >
            ‹
          </button>
          <button
            v-if="(preview.index ?? 0) < preview.gallery.length - 1"
            class="step forward"
            :aria-label="$t('overlay.mediaNext')"
            @click="step(1)"
          >
            ›
          </button>
        </template>
        <a
          v-if="preview.gallery"
          class="save"
          :href="preview.url"
          download
          target="_blank"
          rel="noopener noreferrer"
          >{{ $t('overlay.mediaSave') }}</a
        >
      </div>
    </Transition>
  </Teleport>
</template>

<script setup lang="ts">
import UiFileName from '@/components/ui/UiFileName.vue';
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { useUiStore } from '@/stores/ui';
import CloseButton from '@/components/common/CloseButton.vue';

const uiStore = useUiStore();
const preview = computed(() => uiStore.imagePreview);

const close = () => {
  uiStore.closeImagePreview();
};

const zoom = ref(1),
  x = ref(0),
  y = ref(0);
let drag: { x: number; y: number; startX: number; startY: number } | undefined;
function scale(value: number) {
  zoom.value = Math.max(1, Math.min(6, value));
  if (zoom.value === 1) x.value = y.value = 0;
}
watch(preview, () => {
  scale(1);
  drag = undefined;
});
function step(delta: number) {
  const gallery = preview.value?.gallery;
  const index = (preview.value?.index ?? 0) + delta;
  if (gallery?.[index]) uiStore.openImagePreview({ ...gallery[index], index, gallery });
}
function begin(e: PointerEvent) {
  if (!e.isPrimary || e.button) return;
  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  drag = { x: x.value, y: y.value, startX: e.clientX, startY: e.clientY };
}
function move(e: PointerEvent) {
  if (!drag || zoom.value === 1 || !e.isPrimary) return;
  x.value = drag.x + e.clientX - drag.startX;
  y.value = drag.y + e.clientY - drag.startY;
}
function end(e: PointerEvent) {
  if (
    drag &&
    zoom.value === 1 &&
    Math.abs(e.clientX - drag.startX) > Math.max(45, Math.abs(e.clientY - drag.startY) * 2)
  )
    step(e.clientX < drag.startX ? 1 : -1);
  drag = undefined;
}
const onKeydown = (event: KeyboardEvent) => {
  if (preview.value?.gallery && ['ArrowLeft', 'ArrowRight'].includes(event.key)) {
    event.preventDefault();
    step(event.key === 'ArrowLeft' ? -1 : 1);
  }
  if (event.key === 'Escape' && preview.value) {
    event.preventDefault();
    close();
  }
};

// 打开时锁定页面滚动并注册 ESC；关闭时恢复
const syncLock = (open: boolean) => {
  if (typeof document === 'undefined') return;
  if (open) {
    document.addEventListener('keydown', onKeydown);
    document.body.style.overflow = 'hidden';
  } else {
    document.removeEventListener('keydown', onKeydown);
    document.body.style.overflow = '';
  }
};

watch(preview, (value) => syncLock(!!value), { immediate: true });

onBeforeUnmount(() => syncLock(false));
</script>

<style scoped>
.image-lightbox {
  position: fixed;
  inset: 0;
  z-index: 4000;
  background: var(--overlay-scrim);
  display: flex;
  align-items: center;
  justify-content: center;
  /* 移动端安全区适配 */
  padding: calc(12px + env(safe-area-inset-top, 0px)) calc(12px + env(safe-area-inset-right, 0px))
    calc(12px + env(safe-area-inset-bottom, 0px)) calc(12px + env(safe-area-inset-left, 0px));
  box-sizing: border-box;
}

.image-lightbox__stage {
  max-width: 100%;
  max-height: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  min-width: 0;
  min-height: 0;
}

.step,
.save {
  position: absolute;
  z-index: 1;
  color: var(--lightbox-text);
  background: var(--overlay-scrim);
  cursor: pointer;
  border: 0;
  border-radius: 22px;
}
.step {
  top: 50%;
  transform: translateY(-50%);
  width: 44px;
  height: 44px;
  font-size: 26px;
}
.back {
  left: 10px;
}
.forward {
  right: 10px;
}
.save {
  padding: 6px 14px;
  bottom: 16px;
  font-size: 13px;
}
.image-lightbox__img {
  touch-action: pinch-zoom;
  /* 最大预览面积：桌面收敛在 1100x780 以内，再叠加视口上限，不铺满全屏 */
  max-width: min(1100px, 88vw);
  max-height: min(780px, 76vh);
  object-fit: contain;
  border-radius: 6px;
  user-select: none;
  -webkit-user-drag: none;
}

/* 移动端屏幕小，适度放宽比例 */
@media (max-width: 767px) {
  .image-lightbox__img {
    max-width: 94vw;
    max-height: 80vh;
  }
}

.image-lightbox__caption {
  flex: none;
  max-width: 80vw;
  font-size: 12px;
  line-height: 1.4;
  color: var(--lightbox-text);
  opacity: 0.85;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

/* bare 变体：按钮本体样式在 CloseButton 组件内，此处只负责灯箱场景的定位与配色覆盖。
   灯箱遮罩永远为深色，颜色不随主题变量；默认约 72% 透明度的白，hover 全亮。 */
.image-lightbox__close {
  position: absolute;
  top: calc(10px + env(safe-area-inset-top, 0px));
  right: calc(10px + env(safe-area-inset-right, 0px));
  z-index: 1;
  --close-btn-color: color-mix(in srgb, var(--lightbox-text) 72%, transparent);
  --close-btn-color-hover: var(--lightbox-text);
}

.lightbox-fade-enter-active,
.lightbox-fade-leave-active {
  transition: opacity 0.16s ease;
}

.lightbox-fade-enter-from,
.lightbox-fade-leave-to {
  opacity: 0;
}
</style>
