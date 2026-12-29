<script setup lang="ts">
import UiNotice from '@/components/ui/UiNotice.vue';
import UiErrorIndicator from '@/components/ui/UiErrorIndicator.vue';
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import AstaCardIcon from './AstaCardIcon.vue';
import { t, currentLocale } from '@/locales';
import './cards.scss';
import { describeSchedule, shortDate } from '@/components/schedules/scheduleFormat';
import AstaActor from './AstaActor.vue';
import { astaApi, useAstaStore, type AstaMessage } from '@/stores/asta';
const props = defineProps<{ message: AstaMessage }>();
const emit = defineEmits<{
  customize: [];
  navigate: [target: { route?: string; workspaceId?: string; conversationId?: string }];
}>();
const asta = useAstaStore();
const detail = ref<any>(null);
const busy = ref(false);
const error = ref('');
const card = computed(() => props.message.card!);
const plan = computed(() => detail.value?.plan);
const definition = computed(() => plan.value?.definition || {});
const timing = computed(() =>
  definition.value.schedule ? describeSchedule(definition.value.schedule) : ''
);
const timezone = computed(() =>
  definition.value.schedule?.timezone === 'Asia/Shanghai' && currentLocale.value === 'zh-CN'
    ? t('asta.beijingTime')
    : definition.value.schedule?.timezone || ''
);
const conversationStatus = computed(() =>
  detail.value?.task_status ? t(`asta.task_${detail.value.task_status}`) : ''
);
let timer: ReturnType<typeof setInterval> | undefined;
let disposed = false;
let generation = 0;
let request = 0;
const enableError = ref('');
async function refresh() {
  if (!['schedule', 'conversation'].includes(card.value.type)) return;
  const owner = generation;
  const serial = ++request;
  const id = props.message.id;
  try {
    const result = await astaApi(`/cards/${encodeURIComponent(id)}`);
    if (!disposed && owner === generation && serial === request) {
      detail.value = result;
      error.value = '';
      if (definition.value.enabled || detail.value?.deleted) enableError.value = '';
    }
  } catch (failure) {
    if (!disposed && owner === generation && serial === request)
      error.value = (failure as Error).message;
  }
}
async function answer(index: number) {
  if (busy.value || props.message.answer !== undefined) return;
  const owner = generation;
  busy.value = true;
  error.value = '';
  try {
    await asta.answer(props.message.id, index);
  } catch (failure) {
    if (owner === generation) error.value = (failure as Error).message;
  } finally {
    if (owner === generation) busy.value = false;
  }
}
async function enable() {
  if (busy.value || !Number.isInteger(definition.value.revision)) return;
  const owner = generation;
  busy.value = true;
  try {
    await astaApi(`/cards/${encodeURIComponent(props.message.id)}/enable`, {
      method: 'POST',
      body: JSON.stringify({ revision: definition.value.revision })
    });
    if (owner === generation) {
      enableError.value = '';
      await refresh();
    }
  } catch (failure) {
    if (owner === generation) {
      enableError.value = (failure as Error).message;
      await refresh();
    }
  } finally {
    if (owner === generation) busy.value = false;
  }
}
watch(
  () => props.message.id,
  () => {
    enableError.value = '';
    generation++;
    detail.value = null;
    error.value = '';
    busy.value = false;
    clearInterval(timer);
    void refresh();
    if (card.value.type === 'schedule') {
      timer = setInterval(() => {
        if (!document.hidden && !detail.value?.deleted && !busy.value) void refresh();
      }, 15000);
    }
  },
  { immediate: true }
);
onBeforeUnmount(() => {
  disposed = true;
  generation++;
  clearInterval(timer);
});
</script>
<template>
  <div
    class="asta-card"
    :data-card-type="card.type"
    :aria-busy="busy || (['schedule', 'conversation'].includes(card.type) && !detail && !error)"
  >
    <template v-if="card.type === 'ask_user'">
      <div
        class="asta-card-options"
        :class="{ answered: message.answer !== undefined }"
        role="group"
        :aria-label="card.question"
      >
        <button
          v-for="(option, index) in card.options"
          :key="option"
          class="asta-card-option"
          type="button"
          :disabled="busy || message.expired || message.answer !== undefined"
          :class="{ selected: message.answer === index }"
          :aria-pressed="message.answer === index"
          @click="answer(index)"
        >
          <span>{{ option }}</span
          ><AstaCardIcon kind="check" />
        </button>
      </div>
    </template>
    <template v-else-if="card.type === 'avatar'">
      <div class="asta-card-head">
        <div class="asta-card-tile is-portrait">
          <AstaActor
            v-if="asta.snapshot"
            :appearance="asta.snapshot.settings.appearance"
            portrait
          />
        </div>
        <div class="asta-card-head-text">
          <div class="asta-card-title">{{ asta.snapshot?.name }}</div>
          <div class="asta-card-sub">{{ $t('asta.editAvatar') }}</div>
        </div>
      </div>
      <button class="asta-card-action" type="button" @click="emit('customize')">
        {{ $t('asta.customize') }}
      </button>
    </template>
    <template v-else-if="card.type === 'settings'">
      <div class="asta-card-head">
        <div class="asta-card-tile"><AstaCardIcon kind="sliders" /></div>
        <div class="asta-card-head-text">
          <div class="asta-card-title">{{ $t('asta.personalizationTitle') }}</div>
          <div class="asta-card-sub">{{ $t('asta.personalizationSubtitle') }}</div>
        </div>
      </div>
      <button
        class="asta-card-action"
        type="button"
        @click="emit('navigate', { route: '/settings/personalization' })"
      >
        {{ $t('asta.openSettings') }}
      </button>
    </template>
    <template v-else-if="card.type === 'conversation'">
      <div class="asta-card-head">
        <div class="asta-card-tile" :class="{ 'is-loading': !detail && !error }">
          <AstaCardIcon kind="chat" />
        </div>
        <div class="asta-card-head-text">
          <div class="asta-card-title has-feedback">
            <span>{{ detail?.title || $t('asta.conversationTitle') }}</span
            ><UiErrorIndicator :message="error" :retry="() => refresh()" />
          </div>
          <div class="asta-card-sub">
            {{ error && !detail ? $t('asta.unavailable') : detail?.workspace || $t('asta.loading')
            }}<span v-if="detail && conversationStatus" class="asta-card-status">{{
              conversationStatus
            }}</span>
          </div>
        </div>
      </div>
      <button
        class="asta-card-action"
        type="button"
        :disabled="!detail"
        @click="
          emit('navigate', { workspaceId: card.workspace_id, conversationId: card.conversation_id })
        "
      >
        {{ $t('asta.openConversation') }}
      </button>
    </template>
    <template v-else-if="card.type === 'schedule'">
      <div v-if="detail?.deleted" class="asta-card-head">
        <div class="asta-card-tile"><AstaCardIcon kind="clock" /></div>
        <div class="asta-card-head-text">
          <div class="asta-card-title">{{ $t('asta.scheduleTitle') }}</div>
          <div class="asta-card-sub">{{ $t('asta.deleted') }}</div>
        </div>
      </div>
      <template v-else-if="plan">
        <div class="asta-card-head">
          <div class="asta-card-tile"><AstaCardIcon kind="clock" /></div>
          <div class="asta-card-head-text">
            <div class="asta-card-title has-feedback">
              <span>{{ definition.name }}</span
              ><UiErrorIndicator
                :message="error || enableError"
                :retry="error ? refresh : enable"
                :busy="busy"
              />
            </div>
            <div class="asta-card-sub">
              {{ timing }}<template v-if="timezone"> ({{ timezone }})</template>
            </div>
          </div>
        </div>
        <div v-if="definition.enabled && plan.next_at" class="asta-card-sub">
          {{ $t('asta.nextRun', { time: shortDate(plan.next_at, definition.schedule?.timezone) }) }}
        </div>
        <div v-if="definition.description" class="asta-card-body">{{ definition.description }}</div>
        <button
          class="asta-card-action"
          :class="{ primary: !definition.enabled, 'is-done': definition.enabled }"
          type="button"
          :disabled="busy || definition.enabled"
          @click="enable"
        >
          <AstaCardIcon v-if="definition.enabled" kind="check" /><template
            v-if="definition.enabled"
            >{{ $t('asta.enabled') }}</template
          ><template v-else>{{ busy ? $t('asta.enabling') : $t('asta.enablePlan') }}</template>
        </button>
      </template>
      <template v-else-if="error"
        ><div class="asta-card-head">
          <div class="asta-card-tile"><AstaCardIcon kind="clock" /></div>
          <div class="asta-card-title">
            {{ $t('asta.scheduleTitle')
            }}<UiErrorIndicator :message="error" :retry="() => refresh()" />
          </div>
        </div>
        <button class="asta-card-action" type="button" @click="refresh()">
          {{ $t('asta.retry') }}
        </button></template
      >
      <template v-else
        ><div class="asta-card-head">
          <div class="asta-card-tile is-loading" />
          <div class="asta-card-head-text">
            <span class="asta-card-skeleton" /><span class="asta-card-skeleton" />
          </div>
        </div>
        <button class="asta-card-action" type="button" disabled>
          {{ $t('asta.enablePlan') }}
        </button></template
      >
    </template>
    <UiNotice v-if="card.type === 'ask_user'" :message="error" />
  </div>
</template>
