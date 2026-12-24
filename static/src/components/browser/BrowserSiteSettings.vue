<script setup lang="ts">
import { computed, inject, ref, watch } from 'vue';
import { browserControlsKey } from './useBrowserControls';
import BrowserIcon from './BrowserIcon.vue';
import SitePermissionRows from './SitePermissionRows.vue';

const { store, changeSiteRule } = inject(browserControlsKey)!;
const settings = computed(() => store.snapshot?.siteSettings);
const defaults = computed(() => store.snapshot?.siteDefaults);
const origins = computed(() => Object.keys(settings.value?.sites || {}).sort());
const selected = ref('');
watch(origins, (items) => {
  if (!items.includes(selected.value)) selected.value = '';
});
</script>

<template>
  <div v-if="settings && defaults" class="nb-site-settings">
    <h3>{{ $t('browser.siteDefaults') }}</h3>
    <SitePermissionRows
      :origin="null"
      :defaults="defaults"
      :can-reset="settings.canResetDefaults"
      @change="changeSiteRule"
    />
    <template v-if="origins.length">
      <h3>{{ $t('browser.siteOverrides') }}</h3>
      <template v-for="origin in origins" :key="origin">
        <button
          type="button"
          class="nb-setting nb-setting-link site-entry"
          :aria-expanded="selected === origin"
          @click="selected = selected === origin ? '' : origin"
        >
          <span dir="ltr">{{ origin }}</span>
          <BrowserIcon name="chevronDown" />
        </button>
        <SitePermissionRows
          v-if="selected === origin"
          :origin="origin"
          :rules="settings.sites[origin]"
          :defaults="defaults"
          @change="changeSiteRule"
        />
      </template>
    </template>
  </div>
</template>

<style scoped>
.nb-site-settings h3 {
  height: 28px;
  line-height: 28px;
  padding: 0 8px;
  margin: 0;
  font-size: 13px;
  font-weight: 500;
  color: var(--text-secondary);
}
.nb-site-settings h3:not(:first-child) {
  margin-top: 20px;
}
.site-entry span {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.site-entry[aria-expanded='true'] .nb-icon {
  transform: none;
}
</style>
