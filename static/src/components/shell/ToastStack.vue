<template>
  <div class="toast-stack">
    <transition-group name="quota-toast-fade" tag="div">
      <div
        v-for="toast in toasts"
        :key="toast.id"
        :role="toast.type === 'error' ? 'alert' : 'status'"
        :class="['app-toast', toast.type ? `app-toast--${toast.type}` : '']"
      >
        <div class="app-toast-body">
          <div v-if="toast.title" class="app-toast-title">{{ toast.title }}</div>
          <div class="app-toast-message">{{ toast.message }}</div>
        </div>
        <CloseButton
          v-if="toast.closable !== false"
          size="sm"
          :label="$t('shell.closeNotification')"
          @mousedown.prevent
          @click="dismiss(toast.id)"
        />
      </div>
    </transition-group>
  </div>
</template>

<script setup lang="ts">
import { storeToRefs } from 'pinia';
import { useUiStore } from '@/stores/ui';
import CloseButton from '@/components/common/CloseButton.vue';

const uiStore = useUiStore();
const { toastQueue: toasts } = storeToRefs(uiStore);
const dismiss = (id: number) => uiStore.dismissToast(id);
</script>

<style>
.quota-toast-fade-enter-active,
.quota-toast-fade-leave-active {
  transition:
    opacity 0.2s ease,
    transform 0.2s ease;
}

.quota-toast-fade-enter-from,
.quota-toast-fade-leave-to {
  opacity: 0;
  transform: translateX(20px);
}

.toast-stack {
  position: fixed;
  top: min(96px, 12dvh);
  right: 32px;
  width: min(320px, calc(100vw - 32px));
  display: flex;
  flex-direction: column;
  gap: 12px;
  z-index: 2600;
  max-height: calc(88dvh - 12px);
  overflow-y: auto;
  overscroll-behavior: contain;
  pointer-events: none;
}

.app-toast {
  pointer-events: auto;
  display: flex;
  align-items: flex-start;
  gap: 12px;
  padding: 12px 14px;
  border-radius: 14px;
  background: var(--surface-base);
  border: 1px solid var(--border-strong);
  box-shadow: 0 12px 30px var(--shadow-color);
  color: var(--text-primary);
}

.app-toast::before {
  content: '';
  width: 4px;
  border-radius: 999px;
  background: var(--text-secondary);
  align-self: stretch;
}

.app-toast--success::before {
  background: var(--state-success);
}

.app-toast--warning::before {
  background: var(--state-warning);
}

.app-toast--error::before {
  background: var(--state-danger);
}

.app-toast-body {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
  overflow-wrap: anywhere;
}

.app-toast-title {
  font-weight: 600;
}

.app-toast-message {
  max-height: 24dvh;
  overflow-y: auto;
  user-select: text;
  overscroll-behavior: contain;
  font-size: 13px;
  line-height: 1.4;
}

/* .toast-close 已移除：Toast 关闭按钮统一改用 common/CloseButton.vue（boxed sm） */
.toast-stack > div {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
@media (prefers-reduced-motion: reduce) {
  .quota-toast-fade-enter-active,
  .quota-toast-fade-leave-active {
    transition: none;
  }
}
</style>
