<template>
  <header class="nb-tabbar">
    <div ref="strip" class="nb-tabs" role="tablist" :aria-label="$t('browser.title')">
      <div
        v-for="tab in store.tabs"
        :key="tab.id"
        class="nb-tab"
        :class="{ active: tab.id === store.active?.id, dragging: dragged === tab.id }"
        role="tab"
        :aria-selected="tab.id === store.active?.id"
        :tabindex="tab.id === store.active?.id ? 0 : -1"
        draggable="true"
        @click="selectTab(tab.id)"
        @auxclick.middle.prevent="store.command('close', undefined, tab.id)"
        @contextmenu.prevent.stop="tabContext($event, tab.id)"
        @dragstart="dragStart($event, tab.id)"
        @dragover.prevent
        @drop.prevent="drop(tab.id)"
        @dragend="dragged = ''"
        @keydown="tabKeys($event, tab.id)"
      >
        <BrowserIcon v-if="tab.section" :name="internalPageIcons[tab.section]" />
        <BrowserIcon v-else-if="tab.loading && !tab.favicon" name="refreshCw" class="nb-spinning" />
        <BrowserSiteIcon v-else :src="tab.favicon" :url="tab.url" />
        <span class="nb-tab-title">{{ browserTabLabel(tab) }}</span>
        <button
          v-if="tab.site && tab.audible"
          type="button"
          class="nb-tab-close nb-tab-sound"
          :aria-label="$t(tab.muted ? 'browser.unmuteSite' : 'browser.muteSite')"
          :data-tooltip="$t(tab.muted ? 'browser.unmuteSite' : 'browser.muteSite')"
          @keydown.stop
          @click.stop="
            store.command(
              'site-rule',
              { origin: tab.site.origin, key: 'sound', value: tab.muted ? 'allow' : 'block' },
              tab.id
            )
          "
        >
          <BrowserIcon :name="tab.muted ? 'volumeOff' : 'volumeOn'" />
        </button>
        <button
          class="nb-tab-close"
          tabindex="-1"
          :aria-label="$t('browser.closeTab')"
          @click.stop="store.command('close', undefined, tab.id)"
        >
          <BrowserIcon name="x" />
        </button>
      </div>
    </div>
    <BrowserButton
      name="plus"
      :label="$t('browser.newTab')"
      :disabled="!store.snapshot"
      @click="newTab"
    />
    <div class="nb-tabbar-space"></div>
    <BrowserButton
      name="chevronDown"
      :label="$t('browser.tabSearch')"
      @click="togglePicker"
    /><BrowserButton
      v-if="popoutWindow"
      name="panelRight"
      :label="$t('browser.dock')"
      @click="store.command('dock')"
    /><template v-else
      ><BrowserButton
        v-if="canPopout"
        name="popOut"
        :label="$t('browser.popOut')"
        :disabled="!store.snapshot"
        @click="store.command('popout')" /><BrowserButton
        name="x"
        :label="$t('browser.close')"
        @click="store.hide()"
    /></template>
  </header>
</template>
<script setup lang="ts">
import { inject, onMounted, ref, watch } from 'vue';
import { browserControlsKey } from './useBrowserControls';
import BrowserIcon from './BrowserIcon.vue';
import BrowserButton from './BrowserButton.vue';
import BrowserSiteIcon from './BrowserSiteIcon.vue';
import { browserTabLabel, internalPageIcons } from './internalPages';
import { browserCanPopout, browserPopoutWindow } from './types';
const { store, dragged, selectTab, tabContext, dragStart, drop, tabKeys, newTab, togglePicker } =
  inject(browserControlsKey)!;
const popoutWindow = browserPopoutWindow();
const canPopout = browserCanPopout();
const strip = ref<HTMLElement>();
function revealActiveTab() {
  strip.value?.querySelector('.nb-tab.active')?.scrollIntoView({
    block: 'nearest',
    inline: 'nearest'
  });
}
onMounted(revealActiveTab);
watch(() => store.active?.id, revealActiveTab, { flush: 'post' });
</script>
