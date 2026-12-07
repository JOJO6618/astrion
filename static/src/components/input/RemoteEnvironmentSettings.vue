<template>
  <section
    v-if="binding || error"
    class="permission-switcher__group permission-switcher__remote"
    :aria-label="$t('input.remoteEnvironment')"
  >
    <div class="permission-switcher__group-title">{{ $t('input.remoteEnvironment') }}</div>
    <template v-if="binding">
      <div class="remote-environment__target">{{ binding.device }} · {{ binding.workspace }}</div>
      <div v-for="group in groups" :key="group.field">
        <div class="permission-switcher__group-title">{{ $t(group.label) }}</div>
        <button
          v-for="option in group.options"
          :key="option.value"
          type="button"
          class="permission-switcher__item"
          :aria-pressed="binding.environment[group.field] === option.value"
          :class="{ active: binding.environment[group.field] === option.value }"
          :disabled="
            busy ||
            !binding.policy ||
            (option.value === 'direct' && (!binding.policy.allow_direct || locked)) ||
            (group.field === 'network_access' && binding.environment.execution_mode === 'direct')
          "
          @click="save(group.field, option.value)"
        >
          <span class="permission-switcher__item-label">{{ $t(option.label) }}</span>
          <UiIcon
            v-if="binding.environment[group.field] === option.value"
            name="check"
            class="permission-switcher__item-check"
          />
        </button>
      </div>
    </template>
    <div v-if="error" role="status" class="remote-environment__target">{{ error }}</div>
    <button
      v-if="error"
      type="button"
      class="permission-switcher__item"
      :disabled="busy"
      @click="load"
    >
      {{ $t('input.remoteRetry') }}
    </button>
  </section>
</template>
<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import UiIcon from '@/components/ui/UiIcon.vue';
import { t } from '@/locales';

type Environment = { execution_mode: 'sandbox' | 'direct'; network_access: 'restricted' | 'full' };
type Binding = {
  id: string;
  device: string;
  workspace: string;
  environment: Environment;
  policy: { allow_direct: boolean } | null;
};
const props = defineProps<{ workspace: string; conversation: string; locked: boolean }>();
const emit = defineEmits<{ resize: [] }>();
const binding = ref<Binding | null>(null);
const error = ref('');
const busy = ref(false);
const groups = [
  {
    field: 'execution_mode',
    label: 'input.executionEnv',
    options: [
      { value: 'sandbox', label: 'input.executionSandbox' },
      { value: 'direct', label: 'input.executionFullAccess' }
    ]
  },
  {
    field: 'network_access',
    label: 'input.networkPermission',
    options: [
      { value: 'restricted', label: 'appUi.networkRestricted' },
      { value: 'full', label: 'appUi.networkFull' }
    ]
  }
] as const;
const endpoint = computed(
  () =>
    `/api/remote/workspaces/${encodeURIComponent(props.workspace)}/conversations/${encodeURIComponent(props.conversation)}/environment`
);
let active: AbortController | undefined;
let timer: ReturnType<typeof setTimeout> | undefined;

async function request(
  url: string,
  signal: AbortSignal,
  init?: RequestInit
): Promise<Binding | null> {
  const response = await fetch(url, { ...init, signal, cache: 'no-store' });
  if (!response.ok)
    throw new Error(t(response.status === 409 ? 'input.remoteChanged' : 'input.remoteUnavailable'));
  return (await response.json()).binding;
}
function start() {
  clearTimeout(timer);
  active?.abort();
  active = new AbortController();
  busy.value = true;
  error.value = '';
  return active.signal;
}
async function load() {
  const signal = start();
  try {
    const current = await request(endpoint.value, signal);
    if (signal.aborted) return;
    binding.value = current;
    if (current) {
      const live = await request(
        `${endpoint.value}?binding_id=${encodeURIComponent(current.id)}`,
        signal
      );
      if (!signal.aborted) binding.value = live;
    }
  } catch (err) {
    if (!signal.aborted)
      error.value = err instanceof Error ? err.message : t('input.remoteUnavailable');
  } finally {
    if (!signal.aborted) {
      busy.value = false;
      timer = setTimeout(load, binding.value ? 30000 : 5000);
    }
  }
}
async function save(field: keyof Environment, value: string) {
  const current = binding.value;
  if (!current || !current.policy || busy.value || current.environment[field] === value) return;
  const signal = start();
  try {
    const updated = await request(endpoint.value, signal, {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        binding_id: current.id,
        expected: current.environment,
        environment: { ...current.environment, [field]: value }
      })
    });
    if (!signal.aborted) binding.value = updated;
  } catch (err) {
    if (!signal.aborted) {
      current.policy = null;
      error.value = err instanceof Error ? err.message : t('input.remoteUnavailable');
    }
  } finally {
    if (!signal.aborted) {
      busy.value = false;
      timer = setTimeout(load, 30000);
    }
  }
}
watch(
  endpoint,
  () => {
    binding.value = null;
    void load();
  },
  { immediate: true }
);
watch(
  () => !!binding.value || !!error.value,
  () => emit('resize'),
  { flush: 'post' }
);
onBeforeUnmount(() => {
  clearTimeout(timer);
  active?.abort();
});
</script>
