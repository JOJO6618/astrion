<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import UiErrorIndicator from '@/components/ui/UiErrorIndicator.vue';
import UiNotice from '@/components/ui/UiNotice.vue';
import UiSelect from '@/components/ui/UiSelect.vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';
import { isViewVisible, onViewVisibilityChange } from '@/app/methods/ui/viewVisibility';
import { computerRequest } from '@/stores/computerUse';
import { isWindowsDesktopShell } from '@/utils/desktopPlatform';
import { createSaveQueue } from '@/utils/saveQueue';
import { t } from '@/locales';
import '@/components/computer-use/computer.scss';

interface Config {
  enabled: boolean;
  animation: boolean;
  clickEffect: 'rays' | 'ring';
  scope: 'full' | 'limited';
  detached: { id: string; name: string; count: number }[];
  grants: {
    id: string;
    name: string;
    bundle: string;
    owner: string;
    kind?: 'adminAccess' | 'desktopAccess';
    displayNumber?: number;
  }[];
}
const props = defineProps<{ active: boolean }>();
const windows = isWindowsDesktopShell();
const permissions = [
  { field: 'accessibility', kind: 'ax', title: 'computer.ax' },
  { field: 'screen_recording', kind: 'screen', title: 'computer.screen' }
] as const;
type Permission = (typeof permissions)[number];
type PermissionState = Partial<Record<Permission['field'], boolean>>;
const scopes = computed(() => [
  { value: 'full', label: t('computer.full') },
  { value: 'limited', label: t('computer.limited') }
]);
const clickEffects = computed(() => [
  { value: 'rays', label: t('computer.clickRays') },
  { value: 'ring', label: t('computer.clickRing') }
]);
const config = ref<Config>();
const permissionState = ref<PermissionState>({});
const checking = ref(false);
const opening = ref(false);
const saving = ref(false);
const loading = ref(false);
const operationError = ref('');
const error = ref('');
const permissionError = ref('');
let revision = 0;
let checkRevision = 0;
let disposed = false;
let unwatchVisibility: (() => void) | undefined;
let pending = {};

async function load(op = 'settings', args: Record<string, unknown> = {}) {
  if (disposed || (op === 'settings' && saving.value)) return;
  const current = ++revision;
  saving.value = op !== 'settings';
  loading.value = true;
  if (saving.value) operationError.value = '';
  try {
    const result = await computerRequest<Config>(op, args);
    if (current !== revision) return;
    config.value = result;
    error.value = '';
  } catch (e) {
    if (current !== revision) return;
    const message = e instanceof Error ? e.message : String(e);
    if (op === 'settings') error.value = message;
    else operationError.value = message;
  } finally {
    if (current === revision) {
      saving.value = false;
      loading.value = false;
    }
  }
}
const saves = createSaveQueue({
  async run() {
    const patch = pending;
    pending = {};
    await load('configure', patch);
  }
});
function configure(patch: Record<string, unknown>) {
  Object.assign(pending, patch);
  saves.schedule();
  void saves.flush();
}
function grantSource(owner: string): string {
  // Only the workspace and its conversation form a hierarchy. Preserve opaque IDs.
  try {
    const parts: unknown = JSON.parse(owner);
    if (Array.isArray(parts) && parts.length === 2 && parts.every((v) => typeof v === 'string')) {
      return parts.join(' / ');
    }
  } catch {
    return owner;
  }
  return owner;
}
function permissionLabel(field: Permission['field']) {
  const value = permissionState.value[field];
  if (typeof value === 'boolean') {
    const status = t(value ? 'quickEntry.permissionGranted' : 'quickEntry.permissionDenied');
    return permissionError.value ? t('computer.lastPermission', { status }) : status;
  }
  return t(
    checking.value && !permissionError.value
      ? 'quickEntry.permissionChecking'
      : 'quickEntry.permissionUnknown'
  );
}
async function checkPermissions() {
  if (windows) return;
  if (!props.active || !isViewVisible() || document.hidden || disposed) return;
  const current = ++checkRevision;
  checking.value = true;
  try {
    const result = await computerRequest<PermissionState>('permissions');
    if (current !== checkRevision) return;
    if (permissions.some(({ field }) => typeof result[field] !== 'boolean'))
      throw new Error(t('computer.permissionError'));
    permissionState.value = result;
    permissionError.value = '';
  } catch (e) {
    if (current !== checkRevision) return;
    permissionError.value =
      e instanceof Error && e.message ? e.message : t('computer.permissionError');
  } finally {
    if (current === checkRevision) checking.value = false;
  }
}
async function authorize(item: Permission) {
  if (opening.value || !props.active || permissionState.value[item.field] !== false) return;
  opening.value = true;
  operationError.value = '';
  const title = t(item.title);
  try {
    await computerRequest('privacy', {
      kind: item.kind,
      title,
      instruction: t('computer.dragApp', { permission: title }),
      theme: document.documentElement.dataset.theme
    });
  } catch (e) {
    if (!disposed && props.active)
      operationError.value = e instanceof Error ? e.message : String(e);
  } finally {
    opening.value = false;
  }
}
function refresh() {
  if (!props.active || !isViewVisible() || document.hidden) return;
  void load();
  void checkPermissions();
}
watch(
  () => props.active,
  (active) => {
    if (active) refresh();
    else {
      checkRevision++;
      checking.value = false;
    }
  }
);
onMounted(() => {
  // Preload preferences independently. Native checks only run for the visible tab.
  void load();
  void checkPermissions();
  // A reused settings view can become active without a DOM focus/visibility event.
  // Reload app grants separately from the native macOS permission preflight.
  unwatchVisibility = onViewVisibilityChange((visible) => {
    if (visible && props.active) void load();
  });
  window.addEventListener('focus', refresh);
  document.addEventListener('visibilitychange', refresh);
});
onBeforeUnmount(() => {
  disposed = true;
  revision++;
  checkRevision++;
  saves.cancel();
  unwatchVisibility?.();
  window.removeEventListener('focus', refresh);
  document.removeEventListener('visibilitychange', refresh);
});
</script>
<template>
  <section class="stg-page cu-settings">
    <div class="stg-section-divider">
      <span class="stg-section-divider__label cu-feedback-title">
        <span>{{ $t('computer.title') }}</span>
        <UiErrorIndicator
          :message="error"
          :silent="!active"
          :label="$t('computer.title')"
          :busy="loading"
          :retry="() => load()"
        />
      </span>
    </div>
    <div class="stg-card">
      <div class="stg-toggle-row">
        <span class="stg-row-copy">
          <span class="stg-row-title">{{ $t('computer.defaultOn') }}</span>
          <span class="stg-row-desc">{{
            $t(windows ? 'computer.windowsDesc' : 'computer.defaultDesc')
          }}</span>
        </span>
        <UiSwitch
          v-if="config"
          :checked="config.enabled"
          :disabled="saving"
          :label="$t('computer.defaultOn')"
          @toggle="configure({ enabled: !config.enabled })"
        />
      </div>
      <div class="stg-select-row">
        <span class="stg-row-copy">
          <span class="stg-row-title">{{ $t('computer.scope') }}</span>
          <span class="stg-row-desc">{{
            config
              ? $t(config.scope === 'full' ? 'computer.fullDesc' : 'computer.limitedDesc')
              : $t(error ? 'common.unknownError' : 'common.loading')
          }}</span>
        </span>
        <UiSelect
          v-if="config"
          :model-value="config.scope"
          :options="scopes"
          :disabled="saving"
          align-end
          :label="$t('computer.scope')"
          @update:model-value="(scope) => configure({ scope })"
        />
      </div>
      <div class="stg-toggle-row">
        <span class="stg-row-copy">
          <span class="stg-row-title">{{
            $t(windows ? 'computer.pointerAnimation' : 'computer.animation')
          }}</span>
          <span class="stg-row-desc">{{
            $t(windows ? 'computer.pointerAnimationDesc' : 'computer.animationDesc')
          }}</span>
        </span>
        <UiSwitch
          v-if="config"
          :checked="config.animation"
          :disabled="saving"
          :label="$t(windows ? 'computer.pointerAnimation' : 'computer.animation')"
          @toggle="configure({ animation: !config.animation })"
        />
      </div>
      <div class="stg-select-row">
        <span class="stg-row-copy">
          <span class="stg-row-title">{{ $t('computer.clickEffect') }}</span>
          <span class="stg-row-desc">{{ $t('computer.clickEffectDesc') }}</span>
        </span>
        <UiSelect
          v-if="config"
          :model-value="config.clickEffect"
          :options="clickEffects"
          :disabled="saving"
          align-end
          :label="$t('computer.clickEffect')"
          @update:model-value="(clickEffect) => configure({ clickEffect })"
        />
      </div>
    </div>
    <div v-if="!windows" class="stg-section-divider">
      <span class="stg-section-divider__label cu-feedback-title">
        <span>{{ $t('computer.permission') }}</span>
        <UiErrorIndicator
          :message="permissionError"
          :label="$t('computer.permission')"
          :busy="checking"
          :retry="checkPermissions"
        />
      </span>
    </div>
    <div v-if="!windows" class="stg-card">
      <div
        v-for="item in permissions"
        :key="item.field"
        class="stg-select-row"
        :data-cu-permission="item.kind"
      >
        <span class="stg-row-copy">
          <span class="stg-row-title">{{ $t(item.title) }}</span>
          <span class="stg-row-desc" role="status">{{ permissionLabel(item.field) }}</span>
        </span>
        <button
          type="button"
          class="stg-secondary-button"
          :disabled="opening || permissionState[item.field] !== false"
          :aria-label="$t('computer.grantPermission', { permission: $t(item.title) })"
          @click="authorize(item)"
        >
          {{ $t('computer.grant') }}
        </button>
      </div>
    </div>
    <UiNotice :message="operationError" />
    <div class="stg-section-divider">
      <span class="stg-section-divider__label">{{
        $t(windows ? 'computer.accessGrants' : 'computer.grants')
      }}</span>
    </div>
    <div class="stg-card">
      <div v-if="!config?.grants.length" class="stg-toggle-row">
        <span class="stg-row-desc">{{
          $t(config ? 'computer.none' : error ? 'common.unknownError' : 'common.loading')
        }}</span>
      </div>
      <div v-for="g in config?.grants" :key="g.id" class="stg-action-row">
        <span class="stg-row-copy cu-grant">
          <span class="cu-summary-line">
            <span class="stg-row-title" dir="auto">{{
              g.kind === 'desktopAccess'
                ? $t('computer.displayName', { number: g.displayNumber })
                : g.name
            }}</span>
            <span class="stg-row-desc">{{
              $t(g.owner === '*' ? 'computer.always' : 'computer.session')
            }}</span>
          </span>
          <span v-if="g.kind" class="stg-row-desc">{{
            $t(g.kind === 'adminAccess' ? 'computer.adminLevel' : 'computer.desktopLevel')
          }}</span>
          <span class="stg-row-desc" dir="auto">{{ g.bundle }}</span>
          <span v-if="g.owner !== '*'" class="stg-row-desc" dir="auto">{{
            grantSource(g.owner)
          }}</span>
        </span>
        <button
          type="button"
          class="stg-secondary-button"
          :disabled="saving"
          @click="configure({ revoke: g.id })"
        >
          {{ $t('computer.revoke') }}
        </button>
      </div>
    </div>
    <template v-if="config?.detached?.length">
      <div class="stg-section-divider">
        <span class="stg-section-divider__label">{{ $t('computer.orphans') }}</span>
      </div>
      <div class="stg-card">
        <div v-for="d in config.detached" :key="d.id" class="stg-action-row">
          <span class="cu-summary-line">
            <span class="stg-row-title" dir="auto">{{ d.name }}</span>
            <span class="stg-row-desc">{{ $t('computer.windowCount', d.count) }}</span>
          </span>
          <button
            type="button"
            class="stg-secondary-button"
            :disabled="saving"
            @click="load('recover', { id: d.id })"
          >
            {{ $t('computer.recover') }}
          </button>
        </div>
      </div>
    </template>
  </section>
</template>
