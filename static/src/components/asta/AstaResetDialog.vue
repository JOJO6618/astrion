<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import UiDialog from '@/components/ui/UiDialog.vue';
import UiDialogButton from '@/components/ui/UiDialogButton.vue';
import { useAstaStore, type AstaResetKind } from '@/stores/asta';

const props = defineProps<{ open: boolean; kind: AstaResetKind }>();
const emit = defineEmits<{ close: [] }>();
const asta = useAstaStore();
const error = ref('');
const title = computed(() => props.kind === 'full' ? 'asta.resetAsta' : 'asta.clearContext');
const description = computed(() => props.kind === 'full' ? 'asta.resetAstaConfirm' : 'asta.clearContextConfirm');

watch(() => props.open, () => { error.value = ''; });
async function confirm() {
  error.value = '';
  try {
    await asta.reset(props.kind);
    emit('close');
  } catch (failure) {
    error.value = (failure as Error).message;
  }
}
</script>

<template>
  <UiDialog :open="open" :title="$t(title)" :busy="asta.resetting" @close="emit('close')">
    <p class="ui-dialog-text">{{ $t(description) }}</p>
    <p v-if="error" class="ui-dialog-error" role="alert">{{ error }}</p>
    <template #actions>
      <UiDialogButton :disabled="asta.resetting" @click="emit('close')">{{ $t('asta.cancel') }}</UiDialogButton>
      <UiDialogButton variant="danger" :disabled="asta.saving || asta.resetBusy" @click="confirm">
        {{ $t(asta.resetBusy ? 'asta.resetting' : title) }}
      </UiDialogButton>
    </template>
  </UiDialog>
</template>
