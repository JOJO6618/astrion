<script setup lang="ts">
import { computed, shallowRef, watch } from 'vue';
import UiIconButton from '@/components/ui/UiIconButton.vue';
import UiMenu from '@/components/ui/UiMenu.vue';
import { useComputerStore } from '@/stores/computerUse';
import { t } from '@/locales';

const props = defineProps<{ display?: string }>();
const store = useComputerStore();
const anchor = shallowRef<HTMLElement>();
const actions = computed(() => {
  const list: Array<{
    value: string;
    label: string;
    description: string;
    op: string;
    ref: string;
  }> = [];
  for (const w of store.info.windows) {
    // Only live windows on this display, or windows waiting to be handed back.
    if (props.display ? w.display_ref !== props.display : !w.taken) continue;
    const add = (op: string, label: string) =>
      list.push({
        value: `${op}/${w.window_ref}`,
        label,
        op,
        ref: w.window_ref,
        description: w.title || w.app
      });
    if (props.display && w.display_kind === 'virtual') add('return', t('computer.back'));
    if (w.taken && !props.display) add('giveBack', t('computer.give'));
    if (!w.taken && props.display) add('takeover', t('computer.take'));
  }
  return list;
});
function select(value: string) {
  const action = actions.value.find((a) => a.value === value);
  if (action) void store.act(action.op, { ref: action.ref });
}
function close(restore = false) {
  if (restore) anchor.value?.focus();
  anchor.value = undefined;
}
watch(
  () => store.epoch,
  () => close()
);
watch(actions, (items) => {
  if (!items.length) close();
});
</script>
<template>
  <UiIconButton
    v-if="actions.length"
    icon="ellipsis"
    :label="$t(display ? 'computer.windows' : 'computer.give')"
    :aria-expanded="!!anchor"
    aria-haspopup="menu"
    @click="anchor = anchor ? undefined : ($event.currentTarget as HTMLElement)"
  />
  <UiMenu
    :open="!!anchor"
    :anchor="anchor"
    :items="actions"
    actions
    align-end
    :label="$t('computer.windows')"
    @select="select"
    @close="close"
  />
</template>
