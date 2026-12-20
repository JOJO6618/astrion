<script setup lang="ts">
import UiSwitch from '@/components/ui/UiSwitch.vue';
import UiIcon from '@/components/ui/UiIcon.vue';
import { useComputerStore } from '@/stores/computerUse';
import { isMacDesktopShell } from '@/utils/desktopPlatform';
import DisplayCreator from './DisplayCreator.vue';
import ComputerStatusError from './ComputerStatusError.vue';
import WindowActions from './WindowActions.vue';
import './computer.scss';
const store = useComputerStore();
</script>
<template>
  <section class="qd-window cu-panel">
    <header class="qd-window__header">
      <UiIcon name="computer-use" /><span class="qd-window__title">{{ $t('computer.title') }}</span>
      <ComputerStatusError />
      <WindowActions />
    </header>
    <div v-if="store.info.enabled" class="cu-row">
      <span>{{ $t('computer.pip') }}</span
      ><UiSwitch
        :label="$t('computer.pip')"
        :checked="store.info.pip"
        @toggle="store.act('pip', { value: !store.info.pip })"
      />
    </div>
    <div v-if="store.info.desktop" class="cu-entry">
      <div class="cu-row">
        <strong>{{
          $t(store.info.desktopBusy ? 'computer.desktopBusy' : 'computer.desktopViewing')
        }}</strong>
        <small>{{ $t('computer.displayName', { number: store.info.displayNumber }) }}</small>
      </div>
      <div class="cu-actions">
        <button
          type="button"
          @click="
            store.act(store.info.desktopHeld ? 'giveBack' : 'takeover', { ref: store.info.current })
          "
        >
          {{ $t(store.info.desktopHeld ? 'computer.give' : 'computer.take') }}
        </button>
        <button type="button" @click="store.act('stopDesktop')">
          {{ $t('computer.stopDesktop') }}
        </button>
      </div>
    </div>
    <div v-else-if="store.info.desktopGranted" class="cu-entry">
      <div class="cu-row">
        <strong>{{ $t('computer.desktopGranted') }}</strong>
      </div>
      <div class="cu-actions">
        <button type="button" @click="store.act('stopDesktop')">
          {{ $t('computer.revokeDesktop') }}
        </button>
      </div>
    </div>
    <div v-for="d in store.info.displays" :key="d.display_ref" class="cu-entry">
      <div class="cu-row">
        <strong>{{ d.name }}</strong
        ><small>{{ d.bounds.width }} × {{ d.bounds.height }}</small>
        <WindowActions :display="d.display_ref" />
      </div>
      <div class="cu-actions">
        <button
          type="button"
          :disabled="store.busy"
          @click="store.act('open', { ref: d.display_ref })"
        >
          {{ $t('computer.open') }}
        </button>
        <button
          type="button"
          :disabled="store.busy"
          @click="store.act('remove', { ref: d.display_ref })"
        >
          {{ $t('computer.remove') }}
        </button>
      </div>
    </div>
    <DisplayCreator v-if="store.info.enabled && isMacDesktopShell()" />
  </section>
</template>
