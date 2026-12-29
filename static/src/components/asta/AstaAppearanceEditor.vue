<script setup lang="ts">
import UiErrorIndicator from '@/components/ui/UiErrorIndicator.vue';
import { onBeforeUnmount, ref, watch } from 'vue';
import UiDialog from '@/components/ui/UiDialog.vue';
import UiDialogButton from '@/components/ui/UiDialogButton.vue';
import UiSelect from '@/components/ui/UiSelect.vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';
import AstaActor from './AstaActor.vue';
import { useAstaStore, type AstaAppearance } from '@/stores/asta';
import { t } from '@/locales';
const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ close: [] }>();
const asta = useAstaStore();
const name = ref('');
const appearance = ref<AstaAppearance>({
  material: 'gloss',
  palette: 'apricot',
  blush: true,
  seams: true
});
const busy = ref(false);
const ready = ref(false);
const error = ref('');
let generation = 0;
onBeforeUnmount(() => {
  generation++;
});
async function initialize() {
  const owner = ++generation;
  busy.value = false;
  ready.value = false;
  if (!asta.snapshot) {
    busy.value = true;
    const loaded = await asta.load();
    if (owner !== generation || !props.open) return;
    busy.value = false;
    if (!loaded) {
      error.value = asta.error || t('asta.loading');
      return;
    }
  }
  if (owner !== generation || !props.open) return;
  error.value = '';
  name.value = asta.snapshot!.name;
  appearance.value = { ...asta.snapshot!.settings.appearance };
  ready.value = true;
}
watch(
  () => props.open,
  (open) => {
    if (open) void initialize();
    else generation++;
  },
  { immediate: true }
);
function options(keys: string[]) {
  return keys.map((value) => ({ value, label: t(`asta.${value}` as any) }));
}
async function save() {
  if (busy.value || !ready.value) return;
  const owner = generation;
  const savedName = name.value.trim();
  const savedAppearance = { ...appearance.value };
  busy.value = true;
  try {
    if (!(await asta.configure({ appearance: savedAppearance, name: savedName }))) {
      throw new Error(asta.error || t('asta.loading'));
    }
    if (owner === generation && props.open) emit('close');
  } catch (failure) {
    if (owner === generation) error.value = (failure as Error).message;
  } finally {
    if (owner === generation) busy.value = false;
  }
}
</script>
<template>
  <UiDialog :open="open" :title="$t('asta.appearance')" :busy="busy" @close="emit('close')">
    <div class="asta-editor">
      <div class="asta-editor-preview"><AstaActor v-if="open" :appearance="appearance" /></div>
      <label class="ui-dialog-field">
        <span class="ui-dialog-label"
          >{{ $t('asta.name')
          }}<UiErrorIndicator
            :message="error"
            :retry="!ready ? initialize : undefined"
            :busy="busy"
        /></span>
        <input v-model="name" class="ui-dialog-input" maxlength="120" :disabled="busy || !ready" />
      </label>
      <div class="asta-editor-options">
        <div class="asta-editor-row">
          <span>{{ $t('asta.material') }}</span>
          <UiSelect
            v-model="appearance.material"
            :disabled="busy || !ready"
            :options="options(['plush', 'fabric', 'clay', 'gloss'])"
            :label="$t('asta.material')"
            align-end
          />
        </div>
        <div class="asta-editor-row">
          <span>{{ $t('asta.palette') }}</span>
          <UiSelect
            v-model="appearance.palette"
            :disabled="busy || !ready"
            :options="options(['apricot', 'cream', 'lilac', 'mint', 'sky', 'ink'])"
            :label="$t('asta.palette')"
            align-end
          />
        </div>
        <div class="asta-editor-switches">
          <div class="ui-dialog-switch-row">
            <span>{{ $t('asta.blush') }}</span>
            <UiSwitch
              :checked="appearance.blush"
              :disabled="busy || !ready"
              :label="$t('asta.blush')"
              @toggle="appearance.blush = !appearance.blush"
            />
          </div>
          <div class="ui-dialog-switch-row">
            <span>{{ $t('asta.seams') }}</span>
            <UiSwitch
              :checked="appearance.seams"
              :disabled="busy || !ready"
              :label="$t('asta.seams')"
              @toggle="appearance.seams = !appearance.seams"
            />
          </div>
        </div>
      </div>
    </div>
    <template #actions
      ><UiDialogButton :disabled="busy" @click="emit('close')">{{
        $t('asta.cancel')
      }}</UiDialogButton
      ><UiDialogButton variant="primary" :disabled="busy || !ready" @click="save">{{
        $t('asta.save')
      }}</UiDialogButton></template
    >
  </UiDialog>
</template>
<style scoped>
.asta-editor {
  display: grid;
  gap: 12px;
}
.asta-editor-preview {
  display: flex;
  justify-content: center;
}
.asta-editor-preview :deep(.asta-actor-frame) {
  width: min(100%, clamp(75px, calc((85dvh - 344px) * 1.558), 312px));
  height: auto;
  aspect-ratio: 156 / 100.1;
}
.asta-editor-options {
  min-width: 0;
  display: grid;
  gap: 6px;
}
.asta-editor-row {
  display: grid;
  grid-template-columns: max-content minmax(0, 120px);
  justify-content: space-between;
  align-items: center;
  gap: 12px;
}
.asta-editor-row :deep(.ui-select-trigger) {
  min-width: 0;
}
.asta-editor-switches {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 16px;
}
.asta-editor-switches .ui-dialog-switch-row {
  font-size: 13px;
  gap: 6px;
  cursor: default;
}

@media (max-height: 460px) {
  .asta-editor {
    grid-template-columns: 64px minmax(0, 1fr);
    align-items: center;
  }
  .asta-editor-preview :deep(.asta-actor-frame) {
    width: 100%;
    height: auto;
  }
  .asta-editor-options,
  .ui-dialog-error {
    grid-column: 1 / -1;
  }
}

@media (max-height: 390px) and (min-width: 480px) {
  .asta-editor {
    grid-template-columns: minmax(0, 0.9fr) minmax(0, 1.1fr);
    gap: 8px 16px;
  }
  .asta-editor-preview :deep(.asta-actor-frame) {
    width: 64px;
  }
  .asta-editor-options {
    grid-area: 1 / 2 / span 2;
  }
}
</style>
