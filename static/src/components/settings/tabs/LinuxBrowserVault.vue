<script setup lang="ts">
import { ref } from 'vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';
import { workspaceScopedFetch as fetch } from '@/app/methods/workspaceRequestScope';
import { t } from '@/locales';
import { useUiStore } from '@/stores/ui';

const ui = useUiStore();
interface RecordItem {
  id: string;
  origin: string;
  username: string;
  updatedAt: string | number;
}
interface ImportItem {
  origin: string;
  username: string;
  password: string;
}
const props = defineProps<{
  available: boolean;
  vaultAvailable: boolean;
  records: RecordItem[];
  settings: { save: boolean; autofill: boolean };
}>();
const emit = defineEmits<{ refresh: [] }>();
const busy = ref(false);
const error = ref('');
const editing = ref(false);
const draft = ref<{
  id?: string;
  origin: string;
  username: string;
  password: string;
  expectedUpdatedAt?: string | number;
}>({ origin: '', username: '', password: '' });
const imported = ref<ImportItem[]>([]);
const fileInput = ref<HTMLInputElement | null>(null);

async function post(body: object) {
  const response = await fetch('/api/browser-vault', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
    cache: 'no-store'
  });
  const result = await response.json();
  if (!response.ok || !result.success) throw new Error(result.error || t('browser.vaultError'));
}
async function perform(body: object) {
  if (busy.value) return false;
  busy.value = true;
  error.value = '';
  try {
    await post(body);
    emit('refresh');
    return true;
  } catch (e) {
    error.value = e instanceof Error ? e.message : t('browser.vaultError');
    return false;
  } finally {
    busy.value = false;
  }
}
function edit(item?: RecordItem) {
  draft.value = item
    ? {
        id: item.id,
        origin: item.origin,
        username: item.username,
        password: '',
        expectedUpdatedAt: item.updatedAt
      }
    : { origin: '', username: '', password: '' };
  editing.value = true;
  error.value = '';
}
async function save() {
  if (await perform({ action: 'save', ...draft.value })) {
    editing.value = false;
    draft.value.password = '';
  }
}
async function remove(item: RecordItem) {
  const confirmed = await ui.requestConfirm({
    title: t('browser.vaultDelete'),
    message: t('browser.vaultDeleteConfirm', { site: item.origin, account: item.username }),
    confirmText: t('browser.vaultDelete'),
    cancelText: t('browser.cancel'),
    confirmVariant: 'danger'
  });
  if (!confirmed) return;
  await perform({ action: 'remove', id: item.id, expectedUpdatedAt: item.updatedAt });
}
async function changeSetting(key: 'save' | 'autofill', value: boolean) {
  await perform({ action: 'settings', settings: { ...props.settings, [key]: value } });
}
// RFC 4180 fields, including quoted commas, newlines and escaped quotes.
function parseCsv(text: string): string[][] {
  const rows: string[][] = [];
  let row: string[] = [];
  let field = '';
  let quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') {
        field += '"';
        i++;
      } else if (c === '"') quoted = false;
      else field += c;
    } else if (c === '"' && !field) quoted = true;
    else if (c === ',') {
      row.push(field);
      field = '';
    } else if (c === '\n' || c === '\r') {
      if (c === '\r' && text[i + 1] === '\n') i++;
      row.push(field);
      rows.push(row);
      row = [];
      field = '';
    } else field += c;
  }
  if (quoted) throw new Error(t('browser.vaultCsvInvalid'));
  if (field || row.length) {
    row.push(field);
    rows.push(row);
  }
  return rows;
}
async function chooseFile(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  imported.value = [];
  error.value = '';
  if (!file) return;
  try {
    if (file.size > 4 * 1024 * 1024) throw new Error(t('browser.vaultCsvInvalid'));
    const rows = parseCsv((await file.text()).replace(/^\uFEFF/, ''));
    const headers = (rows.shift() || []).map((x) => x.trim().toLowerCase());
    const site = headers.findIndex((x) => ['url', 'origin', 'website'].includes(x));
    const user = headers.findIndex((x) => ['username', 'user', 'login'].includes(x));
    const password = headers.indexOf('password');
    if (site < 0 || user < 0 || password < 0) throw new Error(t('browser.vaultCsvInvalid'));
    const entries = rows
      .filter((r) => r.some(Boolean))
      .map((r) => ({
        origin: (r[site] || '').trim(),
        username: r[user] || '',
        password: r[password] || ''
      }));
    if (!entries.length || entries.length > 1000 || entries.some((r) => !r.origin || !r.password))
      throw new Error(t('browser.vaultCsvInvalid'));
    const seen = new Set<string>();
    for (const entry of entries) {
      const url = new URL(entry.origin);
      if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password)
        throw new Error(t('browser.vaultCsvInvalid'));
      entry.origin = url.origin;
      const key = JSON.stringify([entry.origin, entry.username]);
      if (
        seen.has(key) ||
        props.records.filter((r) => r.origin === entry.origin && r.username === entry.username)
          .length > 1
      )
        throw new Error(t('browser.vaultCsvDuplicate'));
      seen.add(key);
    }
    imported.value = entries;
  } catch (e) {
    error.value = e instanceof Error ? e.message : t('browser.vaultCsvInvalid');
  }
}
async function importConfirmed() {
  if (busy.value || !imported.value.length) return;
  busy.value = true;
  error.value = '';
  try {
    while (imported.value.length) {
      const entry = imported.value[0];
      const existing = props.records.find(
        (r) => r.origin === entry.origin && r.username === entry.username
      );
      await post({
        action: 'save',
        ...entry,
        ...(existing ? { id: existing.id, expectedUpdatedAt: existing.updatedAt } : {})
      });
      imported.value.shift();
    }
  } catch (e) {
    error.value = e instanceof Error ? e.message : t('browser.vaultError');
  } finally {
    busy.value = false;
    emit('refresh');
  }
}
</script>
<template>
  <div class="stg-section-divider">
    <span class="stg-section-divider__label">{{ $t('browser.vaultStatus') }}</span>
  </div>
  <div class="stg-card vault-settings">
    <div class="vault-row">
      <span>{{ $t(available ? 'browser.vaultInstalled' : 'browser.vaultNotInstalled') }}</span>
    </div>
    <div v-if="!available" class="vault-row">
      <code>sudo bash scripts/setup-linux.sh --browser</code>
    </div>
    <div class="vault-row">
      {{ $t(vaultAvailable ? 'browser.vaultAvailable' : 'browser.vaultUnavailable') }}
    </div>
  </div>
  <div class="stg-section-divider">
    <span class="stg-section-divider__label">{{ $t('browser.vaultTitle') }}</span>
  </div>
  <div class="stg-card vault-settings">
    <label v-for="key in ['save', 'autofill'] as const" :key="key" class="stg-toggle-row">
      <span class="stg-row-copy"
        ><span class="stg-row-title">{{
          $t(key === 'save' ? 'browser.vaultSaveSetting' : 'browser.vaultAutofillSetting')
        }}</span
        ><span class="stg-row-desc">{{
          $t(key === 'save' ? 'browser.vaultSaveSettingDesc' : 'browser.vaultAutofillSettingDesc')
        }}</span></span
      >
      <input
        type="checkbox"
        :checked="settings[key]"
        :disabled="busy || !vaultAvailable"
        @change="changeSetting(key, ($event.target as HTMLInputElement).checked)"
      /><UiSwitch decorative :checked="settings[key]" />
    </label>
    <div v-for="item in records" :key="item.id" class="vault-record">
      <div>
        <strong>{{ item.origin }}</strong>
        <div>{{ item.username }}</div>
      </div>
      <div>
        <button type="button" :disabled="busy || !vaultAvailable" @click="edit(item)">
          {{ $t('browser.vaultEdit') }}
        </button>
        <button type="button" :disabled="busy || !vaultAvailable" @click="remove(item)">
          {{ $t('browser.vaultDelete') }}
        </button>
      </div>
    </div>
    <p v-if="!records.length" class="stg-card-empty">{{ $t('browser.vaultEmpty') }}</p>
    <div class="vault-row">
      <button type="button" :disabled="busy || !vaultAvailable" @click="edit()">
        {{ $t('browser.vaultAdd') }}
      </button>
    </div>
    <div class="vault-row">
      <button type="button" :disabled="busy || !vaultAvailable" @click="fileInput?.click()">
        {{ $t('browser.vaultImport') }}</button
      ><input ref="fileInput" hidden type="file" accept=".csv,text/csv" @change="chooseFile" />
    </div>
    <form v-if="editing" class="vault-form" autocomplete="off" @submit.prevent="save">
      <label
        >{{ $t('browser.vaultSite')
        }}<input
          v-model="draft.origin"
          type="url"
          required
          :readonly="!!draft.id"
          autocomplete="off"
      /></label>
      <label
        >{{ $t('browser.vaultAccount') }}<input v-model="draft.username" autocomplete="off"
      /></label>
      <label
        >{{ $t('browser.password')
        }}<input v-model="draft.password" type="password" required autocomplete="new-password"
      /></label>
      <div>
        <button type="submit" :disabled="busy">{{ $t('browser.vaultSave') }}</button>
        <button
          type="button"
          @click="
            editing = false;
            draft.password = '';
          "
        >
          {{ $t('browser.cancel') }}
        </button>
      </div>
    </form>
    <div v-if="imported.length" class="vault-form">
      <strong>{{ $t('browser.vaultImportPreview', { count: imported.length }) }}</strong>
      <div class="vault-import-list">
        <div v-for="(item, index) in imported" :key="index">
          {{ item.origin }} — {{ item.username }}
          <strong
            v-if="records.some((r) => r.origin === item.origin && r.username === item.username)"
          >
            {{ $t('browser.vaultImportReplace') }}
          </strong>
        </div>
      </div>
      <div>
        <button type="button" :disabled="busy" @click="importConfirmed">
          {{ $t('browser.vaultImportConfirm') }}
        </button>
        <button type="button" :disabled="busy" @click="imported = []">
          {{ $t('browser.cancel') }}
        </button>
      </div>
    </div>
    <p v-if="error" role="alert">{{ error }}</p>
  </div>
</template>
<style scoped>
.vault-row,
.vault-record {
  padding: 12px 0;
}
.vault-record {
  display: flex;
  justify-content: space-between;
  gap: 16px;
  overflow-wrap: anywhere;
}
.vault-record div div {
  color: var(--text-tertiary);
  margin-top: 4px;
}
.vault-settings button {
  height: 32px;
  border: 0;
  border-radius: 8px;
  background: var(--group-card-control);
  color: var(--text-primary);
  padding: 7px 10px;
  cursor: pointer;
}
.vault-settings button:disabled {
  opacity: 0.5;
  cursor: default;
}
.vault-form {
  display: grid;
  gap: 12px;
  padding: 12px 0;
}
.vault-form label {
  display: grid;
  gap: 5px;
}
.vault-form input {
  box-sizing: border-box;
  height: 36px;
  border: 1px solid transparent;
  border-radius: 8px;
  background: var(--group-card-control);
  color: var(--text-primary);
  padding: 8px;
}
.vault-settings code {
  overflow-wrap: anywhere;
}
.vault-import-list {
  max-height: 240px;
  overflow: auto;
  overflow-wrap: anywhere;
}
.vault-import-list strong {
  color: var(--state-warning);
}
</style>
