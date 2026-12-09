<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from 'vue';
import UiDialog from '@/components/ui/UiDialog.vue';
import UiDialogButton from '@/components/ui/UiDialogButton.vue';
import UiSelect from '@/components/ui/UiSelect.vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';
import AstaActor from './AstaActor.vue';
import { useAstaStore, type AstaAppearance } from '@/stores/asta';
import { usePersonalizationStore } from '@/stores/personalization';
import { t } from '@/locales';
const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ close: [] }>();
const asta = useAstaStore();
const personal = usePersonalizationStore();
const name = ref('');
const appearance = ref<AstaAppearance>({ material: 'gloss', palette: 'apricot', blush: true, seams: true });
const busy = ref(false); const ready = ref(false); const error = ref('');
let generation = 0;
onBeforeUnmount(() => { generation++; });
async function initialize() {
  const owner = ++generation;
  busy.value = false; ready.value = false; error.value = '';
  if (!asta.snapshot) {
    busy.value = true;
    const loaded = await asta.load();
    if (owner !== generation || !props.open) return;
    busy.value = false;
    if (!loaded) { error.value = asta.error || t('asta.loading'); return; }
  }
  if (owner !== generation || !props.open) return;
  name.value = asta.snapshot!.name;
  appearance.value = { ...asta.snapshot!.settings.appearance };
  ready.value = true;
}
watch(() => props.open, open => { if (open) void initialize(); else generation++; }, { immediate: true });
function options(keys: string[]) { return keys.map(value => ({ value, label: t(`asta.${value}` as any) })); }
async function save() {
  if (busy.value || !ready.value) return;
  const owner = generation;
  const savedName = name.value.trim();
  const savedAppearance = { ...appearance.value };
  busy.value = true; error.value = '';
  try {
    if (!await asta.configure({ appearance: savedAppearance })) throw new Error(asta.error);
    if (savedName !== asta.snapshot?.name) {
      personal.updateField({ key: 'self_identify', value: savedName });
      const result = await personal.flushAutoSave();
      if (!result?.ok) throw new Error(result?.error || personal.error);
    }
    if (!await asta.load()) throw new Error(asta.error || t('asta.loading'));
    if (owner === generation && props.open) emit('close');
  } catch (failure) { if (owner === generation) error.value = (failure as Error).message; }
  finally { if (owner === generation) busy.value = false; }
}
</script>
<template>
  <UiDialog :open="open" :title="$t('asta.appearance')" :busy="busy" @close="emit('close')">
    <div class="asta-editor-preview"><AstaActor v-if="open" :appearance="appearance" /></div>
    <label class="asta-editor-name"><span>{{ $t('asta.name') }}</span><input v-model="name" class="ui-dialog-input" maxlength="120" :disabled="busy || !ready" /></label>
    <div class="asta-editor-row"><span>{{ $t('asta.material') }}</span><UiSelect v-model="appearance.material" :disabled="busy || !ready" :options="options(['plush','clay','gloss'])" :label="$t('asta.material')" align-end /></div>
    <div class="asta-editor-row"><span>{{ $t('asta.palette') }}</span><UiSelect v-model="appearance.palette" :disabled="busy || !ready" :options="options(['apricot','cream','lilac','mint','sky','ink'])" :label="$t('asta.palette')" align-end /></div>
    <div class="asta-editor-row"><span>{{ $t('asta.blush') }}</span><UiSwitch :checked="appearance.blush" :disabled="busy || !ready" :label="$t('asta.blush')" @toggle="appearance.blush = !appearance.blush" /></div>
    <div class="asta-editor-row"><span>{{ $t('asta.seams') }}</span><UiSwitch :checked="appearance.seams" :disabled="busy || !ready" :label="$t('asta.seams')" @toggle="appearance.seams = !appearance.seams" /></div>
    <p v-if="error" class="asta-error" role="alert">{{ error }} <button v-if="!ready" type="button" :disabled="busy" @click="initialize">{{ $t('asta.retry') }}</button></p>
    <template #actions><UiDialogButton :disabled="busy" @click="emit('close')">{{ $t('asta.cancel') }}</UiDialogButton><UiDialogButton variant="primary" :disabled="busy || !ready" @click="save">{{ $t('asta.save') }}</UiDialogButton></template>
  </UiDialog>
</template>
<style scoped>
.asta-editor-preview { display:flex; justify-content:center; margin:0 0 20px; }
/* Preview at twice the header size so material, seams and blush are readable. */
.asta-editor-preview :deep(.asta-actor) { width:min(312px, 100%); height:auto; aspect-ratio:156 / 100.1; }
.asta-editor-name { display:flex; flex-direction:column; gap:8px; margin-bottom:12px; }
.asta-editor-row { display:flex; justify-content:space-between; align-items:center; gap:20px; min-height:52px; }
.asta-error { color:var(--state-danger); }
</style>
