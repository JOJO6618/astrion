<template>
  <Transition name="nb-popover"><BrowserDownloadsPopover v-if="downloadsOpen" /></Transition>
  <Transition name="nb-popover"
    ><div v-if="picker" class="nb-popover nb-tab-picker">
      <label class="nb-search"
        ><BrowserIcon name="search" /><input
          v-model="tabQuery"
          :placeholder="$t('browser.tabSearch')"
          :aria-label="$t('browser.tabSearch')" /></label
      ><button
        v-for="tab in filteredTabs"
        :key="tab.id"
        class="nb-menu-row"
        @click="selectTab(tab.id)"
      >
        <BrowserIcon v-if="tab.section" :name="internalPageIcons[tab.section]" />
        <BrowserSiteIcon v-else :src="tab.favicon" :url="tab.url" /><span>{{
          browserTabLabel(tab)
        }}</span
        ><BrowserIcon v-if="tab.id === store.active?.id" name="check" />
      </button></div
  ></Transition>
  <BrowserSitePopover />
  <Transition name="nb-popover"
    ><div
      v-if="context"
      class="nb-popover nb-context"
      role="menu"
      :style="{ left: `${context.x}px`, top: `${context.y}px` }"
    >
      <button
        v-for="item in contextActions"
        :key="item.action"
        role="menuitem"
        class="nb-menu-row"
        @click="contextAction(item.action)"
      >
        {{ $t(`browser.${item.label}`) }}
      </button>
    </div></Transition
  >
  <div v-if="permission" class="nb-permission-scrim">
    <section
      class="nb-permission"
      role="dialog"
      aria-modal="true"
      :aria-label="$t('browser.permissionTitle')"
    >
      <BrowserIcon name="info" />
      <h2>{{ $t('browser.permissionTitle') }}</h2>
      <p>{{ permission.origin }}</p>
      <strong>{{ permissionName }}</strong>
      <footer>
        <button
          v-for="decision in ['once', 'always', 'deny', 'block']"
          :key="decision"
          type="button"
          class="nb-text-button"
          :class="{ primary: decision === 'once' }"
          @click="store.command('permission', decision, permission.id)"
        >
          {{ $t(`browser.${decision === 'block' ? 'never' : decision}`) }}
        </button>
      </footer>
    </section>
  </div>
</template>
<script setup lang="ts">
import { inject } from 'vue';
import { browserControlsKey } from './useBrowserControls';
import BrowserIcon from './BrowserIcon.vue';
import BrowserSitePopover from './BrowserSitePopover.vue';
import BrowserSiteIcon from './BrowserSiteIcon.vue';
import BrowserDownloadsPopover from './BrowserDownloadsPopover.vue';
import { browserTabLabel, internalPageIcons } from './internalPages';
const {
  store,
  picker,
  tabQuery,
  downloadsOpen,
  context,
  permission,
  permissionName,
  filteredTabs,
  contextActions,
  selectTab,
  contextAction
} = inject(browserControlsKey)!;
</script>
