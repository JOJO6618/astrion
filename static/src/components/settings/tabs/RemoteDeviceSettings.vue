<script setup lang="ts">
import UiNotice from '@/components/ui/UiNotice.vue';
import UiErrorIndicator from '@/components/ui/UiErrorIndicator.vue';
import { onBeforeUnmount, onMounted, ref } from 'vue';
import UiDialog from '@/components/ui/UiDialog.vue';
import UiDialogButton from '@/components/ui/UiDialogButton.vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';
import { t } from '@/locales';
import { useUiStore } from '@/stores/ui';

type Policy = { allow_direct: boolean; allow_single_full_access: boolean };
type Device = { id: string; name: string; fingerprint: string; relay: string };
type Grant = {
  id: string;
  source: string;
  source_name?: string | null;
  device_name: string;
  workspace_name: string;
};
type Snapshot = { grants: Grant[]; device: Device | null; online: boolean; policy: Policy };
const snapshot = ref<Snapshot>();
const pairing = ref(false);
const busy = ref(false);
const error = ref('');
const relay = ref('');
const name = ref('');
const code = ref('');
const ui = useUiStore();
const controller = new AbortController();
let revision = 0;
let polling = false;
let timer: number;

async function request(path = '', method = 'GET', body?: object) {
  const current = ++revision;
  const resp = await fetch(`/api/remote/device${path}`, {
    method,
    credentials: 'same-origin',
    cache: 'no-store',
    signal: controller.signal,
    headers: body ? { 'Content-Type': 'application/json' } : undefined,
    body: body ? JSON.stringify(body) : undefined
  });
  const data = await resp.json();
  if (current !== revision || controller.signal.aborted) return;
  if (!resp.ok || !data.success) throw new Error(data.error || t('auth.serviceUnavailable'));
  snapshot.value = data;
  error.value = '';
}
function showError(err: unknown) {
  if (!controller.signal.aborted)
    error.value = err instanceof Error ? err.message : t('auth.networkErrorRetry');
}
async function refresh() {
  if (busy.value || pairing.value || polling) return;
  polling = true;
  try {
    await request();
  } catch (err) {
    showError(err);
  } finally {
    polling = false;
  }
}
async function change(path: string, method: string, body?: object) {
  if (busy.value) return;
  busy.value = true;
  error.value = '';
  try {
    await request(path, method, body);
    if (path === '/pair') closeForm();
  } catch (err) {
    showError(err);
  } finally {
    busy.value = false;
  }
}
function closeForm() {
  pairing.value = false;
  code.value = '';
}
async function forget(device: Device) {
  const ok = await ui.requestConfirm({
    title: t('settings.remote.forget'),
    message: t('settings.remote.forgetMessage', { name: device.name }),
    confirmText: t('settings.remote.forget'),
    cancelText: t('common.cancel'),
    confirmVariant: 'danger'
  });
  if (ok && !controller.signal.aborted) await change('/forget', 'POST', { id: device.id });
}
function toggle(key: keyof Policy) {
  const current = snapshot.value;
  if (current?.device)
    void change('/policy', 'PATCH', { id: current.device.id, [key]: !current.policy[key] });
}
onMounted(() => {
  void refresh();
  timer = window.setInterval(() => {
    if (!document.hidden && snapshot.value?.device) void refresh();
  }, 6000);
});
onBeforeUnmount(() => {
  controller.abort();
  window.clearInterval(timer);
  code.value = '';
});
</script>

<template>
  <section class="stg-page">
    <div v-if="snapshot" class="stg-card">
      <div class="stg-action-row">
        <span class="stg-row-copy">
          <span class="stg-row-title"
            >{{ snapshot.device?.name || $t('settings.remote.unpaired')
            }}<UiErrorIndicator :message="pairing ? '' : error"
          /></span>
          <span v-if="snapshot.device" class="stg-row-desc"
            >{{ $t(snapshot.online ? 'settings.remote.online' : 'settings.remote.offline') }}
            {{ snapshot.device.relay }}</span
          >
        </span>
        <button
          v-if="snapshot.device"
          type="button"
          class="stg-secondary-button"
          :disabled="busy"
          @click="forget(snapshot.device)"
        >
          {{ $t('settings.remote.forget') }}
        </button>
        <button
          v-else
          type="button"
          class="stg-secondary-button"
          @click="
            error = '';
            pairing = true;
          "
        >
          {{ $t('settings.remote.pair') }}
        </button>
      </div>
      <template v-if="snapshot.device">
        <div class="stg-action-row">
          <span class="stg-row-copy"
            ><span class="stg-row-title">{{ $t('settings.remote.fingerprint') }}</span
            ><code class="stg-row-desc remote-fingerprint">{{
              snapshot.device.fingerprint
            }}</code></span
          >
        </div>
        <div class="stg-action-row">
          <span class="stg-row-title">{{ $t('settings.remote.allowDirect') }}</span>
          <UiSwitch
            :label="$t('settings.remote.allowDirect')"
            :checked="snapshot.policy.allow_direct"
            :disabled="busy"
            @toggle="toggle('allow_direct')"
          />
        </div>
        <div class="stg-action-row">
          <span class="stg-row-title">{{ $t('settings.remote.allowSingle') }}</span>
          <UiSwitch
            :label="$t('settings.remote.allowSingle')"
            :checked="snapshot.policy.allow_single_full_access"
            :disabled="busy"
            @toggle="toggle('allow_single_full_access')"
          />
        </div>
      </template>
    </div>
    <template v-if="snapshot?.grants?.length">
      <div class="stg-section-divider">
        <span class="stg-section-divider__label">{{ $t('settings.remote.grants') }}</span>
      </div>
      <div class="stg-card">
        <div v-for="grant in snapshot.grants" :key="grant.id" class="stg-action-row">
          <span class="stg-row-title"
            >{{ grant.source_name || grant.source }} → {{ grant.device_name }} /
            {{ grant.workspace_name }}</span
          >
          <button
            type="button"
            class="stg-secondary-button"
            :disabled="busy"
            @click="change(`/grants/${encodeURIComponent(grant.id)}`, 'DELETE')"
          >
            {{ $t('settings.remote.revokeGrant') }}
          </button>
        </div>
      </div>
    </template>
    <p v-if="error && !pairing && !snapshot" class="remote-error" role="alert">
      {{ error }}
      <button v-if="!snapshot" class="stg-secondary-button" @click="refresh">
        {{ $t('settings.remote.retry') }}
      </button>
    </p>
    <UiDialog :open="pairing" :title="$t('settings.remote.pair')" :busy="busy" @close="closeForm">
      <form
        id="remote-pair-form"
        @submit.prevent="
          change('/pair', 'POST', { relay: relay.trim(), name: name.trim(), code: code.trim() })
        "
      >
        <label class="ui-dialog-field"
          ><span class="ui-dialog-label">{{ $t('settings.remote.relay') }}</span
          ><input
            v-model="relay"
            class="ui-dialog-input"
            type="text"
            inputmode="url"
            autocomplete="url"
            autocapitalize="none"
            spellcheck="false"
            placeholder="relay.example.com"
            required
        /></label>
        <label class="ui-dialog-field"
          ><span class="ui-dialog-label">{{ $t('settings.remote.name') }}</span
          ><input v-model="name" class="ui-dialog-input" maxlength="120" required
        /></label>
        <label class="ui-dialog-field"
          ><span class="ui-dialog-label">{{ $t('settings.remote.code') }}</span
          ><input
            v-model="code"
            class="ui-dialog-input"
            type="password"
            autocomplete="one-time-code"
            required
        /></label>
        <UiNotice :message="error" />
      </form>
      <template #actions>
        <UiDialogButton :disabled="busy" @click="closeForm">{{
          $t('common.cancel')
        }}</UiDialogButton>
        <UiDialogButton
          variant="primary"
          type="submit"
          form="remote-pair-form"
          :disabled="busy || !relay.trim() || !name.trim() || !code.trim()"
          >{{ $t('settings.remote.pair') }}</UiDialogButton
        >
      </template>
    </UiDialog>
  </section>
</template>

<style scoped>
.remote-fingerprint {
  overflow-wrap: anywhere;
  user-select: all;
}
.remote-error {
  color: var(--state-danger);
}
</style>
