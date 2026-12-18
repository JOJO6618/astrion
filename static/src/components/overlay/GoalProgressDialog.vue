<template>
  <UiDialog :open="open" :title="$t('goal.title')" :busy="submitting" @close="$emit('close')">
    <div v-if="!isNew" class="goal-status">
      <span>{{ stateLabel }}</span>
      <span>{{ $t('goal.turns') }} {{ progress?.turn_count || 0 }}</span>
    </div>
    <form id="goal-form" @submit.prevent="submit">
      <div class="ui-dialog-field">
        <label class="ui-dialog-label" for="goal-target">{{ $t('goal.target') }}</label>
        <textarea
          id="goal-target"
          ref="targetInput"
          v-model="target"
          class="ui-dialog-textarea goal-target"
          :placeholder="$t('goal.placeholder')"
          :readonly="terminal && !isNew"
          :disabled="submitting"
          maxlength="100000"
        />
      </div>
      <template v-if="isNew || !terminal">
        <div class="ui-dialog-switch-row">
          <span>{{ $t('goal.maxTurns') }}</span>
          <UiSwitch
            :checked="turnsEnabled"
            :disabled="submitting"
            :label="$t('goal.maxTurns')"
            @toggle="turnsEnabled = !turnsEnabled"
          />
        </div>
        <div v-if="turnsEnabled" class="ui-dialog-field">
          <input
            v-model.number="maxTurns"
            class="ui-dialog-input"
            type="number"
            min="1"
            max="10000"
            :disabled="submitting"
            :aria-label="$t('goal.maxTurns')"
          />
        </div>
      </template>
    </form>
    <p v-if="reason" class="ui-dialog-note">{{ reason }}</p>
    <p v-if="!isNew && (progress?.final_summary || progress?.last_message)" class="ui-dialog-text">
      {{ progress?.final_summary || progress?.last_message }}
    </p>
    <p v-if="retryTime" class="ui-dialog-note">
      {{ $t('goal.retryAt', { time: retryTime }) }}
    </p>
    <template #status><UiErrorIndicator :message="validation" /></template>
    <template #actions>
      <UiDialogButton
        v-if="!isNew && !terminal"
        :disabled="submitting"
        @click="$emit('close-goal')"
      >
        {{ $t('goal.closeGoal') }}
      </UiDialogButton>
      <UiDialogButton
        v-if="progress?.status === 'retrying' && !isNew"
        :disabled="submitting"
        @click="$emit('pause')"
      >
        {{ $t('goal.pause') }}
      </UiDialogButton>
      <UiDialogButton
        v-if="terminal && !isNew"
        variant="primary"
        :disabled="taskBusy || submitting"
        @click="createGoal"
      >
        {{ $t('goal.newGoal') }}
      </UiDialogButton>
      <UiDialogButton
        v-if="resumable && !isNew && !dirty"
        variant="primary"
        :disabled="taskBusy || submitting"
        @click="$emit('continue', { max_turns: turnsEnabled ? Number(maxTurns) : null })"
      >
        {{ $t('goal.resume') }}
      </UiDialogButton>
      <UiDialogButton
        v-if="isNew || (!terminal && dirty)"
        type="submit"
        form="goal-form"
        variant="primary"
        :disabled="submitting || (isNew && taskBusy) || !target.trim()"
      >
        {{ isNew ? $t('goal.start') : $t('goal.save') }}
      </UiDialogButton>
    </template>
  </UiDialog>
</template>

<script setup lang="ts">
import UiErrorIndicator from '@/components/ui/UiErrorIndicator.vue';
import { computed, nextTick, ref, watch } from 'vue';
import { t } from '@/locales';
import UiDialog from '@/components/ui/UiDialog.vue';
import UiDialogButton from '@/components/ui/UiDialogButton.vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';
import { goalReason, goalStatusLabel } from '@/utils/goal';

const props = defineProps<{
  open: boolean;
  progress: Record<string, any> | null;
  taskBusy?: boolean;
  submitting?: boolean;
}>();
const emit = defineEmits<{
  (event: 'close'): void;
  (event: 'start', value: { goal: string; max_turns: number | null }): void;
  (event: 'continue', value: { max_turns: number | null }): void;
  (event: 'update', value: { goal: string; max_turns: number | null; goal_version: number }): void;
  (event: 'close-goal'): void;
  (event: 'pause'): void;
}>();
const target = ref('');
const targetInput = ref<HTMLTextAreaElement | null>(null);
const maxTurns = ref(5);
const turnsEnabled = ref(false);
const original = ref({ goal: '', max_turns: null as number | null, goal_version: 0 });
const creating = ref(false);
const validation = ref('');
const terminal = computed(() => ['done', 'stopped'].includes(props.progress?.status));
const isNew = computed(() => creating.value || !props.progress?.goal);
const resumable = computed(() => ['paused', 'blocked'].includes(props.progress?.status));
const dirty = computed(
  () =>
    target.value.trim() !== original.value.goal ||
    (turnsEnabled.value ? Number(maxTurns.value) : null) !== original.value.max_turns
);
const stateLabel = computed(() => goalStatusLabel(props.progress?.status));
const reason = computed(() => (isNew.value ? '' : goalReason(props.progress?.stopped_reason)));
const retryTime = computed(() =>
  !isNew.value && props.progress?.status === 'retrying' && props.progress?.next_retry_at
    ? new Date(props.progress.next_retry_at * 1000).toLocaleTimeString()
    : ''
);
// Only initialize on opening or changing goal identity. Polling must not overwrite edits.
watch(
  [() => props.open, () => props.progress?.run_id],
  () => {
    if (!props.open) return;
    validation.value = '';
    creating.value = false;
    target.value = props.progress?.goal || '';
    turnsEnabled.value = props.progress?.max_turns != null;
    maxTurns.value = props.progress?.max_turns || 5;
    original.value = {
      goal: target.value.trim(),
      max_turns: props.progress?.max_turns ?? null,
      goal_version: Number(props.progress?.goal_version || 0)
    };
  },
  { immediate: true }
);
function createGoal() {
  creating.value = true;
  target.value = '';
  turnsEnabled.value = false;
  maxTurns.value = 5;
  validation.value = '';
  nextTick(() => targetInput.value?.focus());
}
function submit() {
  if (props.submitting || (isNew.value && props.taskBusy) || (!isNew.value && terminal.value))
    return;
  const turns = turnsEnabled.value ? Number(maxTurns.value) : null;
  if (turns != null && (!Number.isSafeInteger(turns) || turns < 1 || turns > 10000)) {
    validation.value = t('goal.invalidLimit');
    return;
  }
  if (!target.value.trim()) return;
  validation.value = '';
  const value = { goal: target.value.trim(), max_turns: turns };
  if (isNew.value) emit('start', value);
  else if (dirty.value) emit('update', { ...value, goal_version: original.value.goal_version });
}
</script>

<style scoped>
.goal-status {
  display: flex;
  flex-wrap: wrap;
  gap: 8px 20px;
  color: var(--text-secondary);
  font-size: 13px;
  line-height: 20px;
}
#goal-form > * + * {
  margin-top: 20px;
}
.goal-target {
  height: 180px;
}
</style>
