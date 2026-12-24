<script setup lang="ts">
import { inject } from 'vue';
import UiPopover from '@/components/ui/UiPopover.vue';
import UiDialog from '@/components/ui/UiDialog.vue';
import UiDialogButton from '@/components/ui/UiDialogButton.vue';
import SitePermissionRows from './SitePermissionRows.vue';
import BrowserIcon from './BrowserIcon.vue';
import { browserControlsKey } from './useBrowserControls';

const { store, siteInfo, siteAnchor, closeSite, changeSiteRule, resetTarget, confirmReset } =
  inject(browserControlsKey)!;
function manageSites() {
  closeSite(false);
  store.showSection('permissions');
}
</script>

<template>
  <UiPopover
    :open="siteInfo"
    :anchor="siteAnchor"
    role="dialog"
    :label="$t('browser.siteInfo')"
    :min-width="352"
    :max-height="620"
    @close="closeSite"
  >
    <div class="nb-site-info ui-popover-scroll" data-native-browser-obscures>
      <header>
        <strong>{{ $t('browser.connection') }}</strong>
        <p dir="ltr">{{ store.active?.url }}</p>
        <small v-if="store.active?.site && !store.active.url.startsWith('https:')">{{
          $t('browser.unverified')
        }}</small>
      </header>
      <SitePermissionRows
        v-if="store.active?.site && store.snapshot?.siteDefaults"
        :key="store.active.site.origin"
        compact
        :origin="store.active.site.origin"
        :rules="store.active.site.rules"
        :defaults="store.snapshot.siteDefaults"
        @change="changeSiteRule"
      />
    </div>
    <button type="button" class="nb-manage-sites" data-popover-item @click="manageSites">
      <span>{{ $t('browser.managePermissions') }}</span>
      <BrowserIcon name="chevronDown" />
    </button>
  </UiPopover>
  <UiDialog
    :open="!!resetTarget"
    :title="$t(resetTarget?.origin ? 'browser.siteReset' : 'browser.defaultReset')"
    @close="resetTarget = null"
  >
    <p class="ui-dialog-text">
      {{ $t(resetTarget?.origin ? 'browser.confirmSiteReset' : 'browser.confirmDefaultReset') }}
    </p>
    <div v-if="resetTarget?.origin" class="ui-dialog-code" dir="ltr">{{ resetTarget.origin }}</div>
    <template #actions>
      <UiDialogButton @click="resetTarget = null">{{ $t('common.cancel') }}</UiDialogButton>
      <UiDialogButton variant="primary" @click="confirmReset">
        {{ $t(resetTarget?.origin ? 'browser.reset' : 'browser.restoreDefaults') }}
      </UiDialogButton>
    </template>
  </UiDialog>
</template>

<style scoped>
.nb-site-info {
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  scrollbar-width: thin;
}
.nb-site-info header {
  padding: 8px;
  border-bottom: 1px solid var(--popover-border);
  margin-bottom: 4px;
}
.nb-site-info strong {
  font-weight: 500;
}
.nb-site-info p {
  margin: 4px 0 0;
  color: var(--text-secondary);
  font-size: 12px;
  overflow-wrap: anywhere;
  user-select: text;
}
.nb-site-info small {
  font-size: 12px;
  color: var(--state-warning);
}
.nb-manage-sites {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex: none;
  height: 32px;
  padding: 0 8px;
  margin-top: 4px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: var(--text-primary);
  font: inherit;
  cursor: pointer;
}
.nb-manage-sites:hover,
.nb-manage-sites:focus-visible {
  background: var(--hover-bg);
}
.nb-manage-sites .nb-icon {
  width: 13px;
  height: 13px;
  color: var(--text-secondary);
  transform: rotate(-90deg);
}
</style>
