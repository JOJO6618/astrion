import { createApp, h } from 'vue';
import { createPinia } from 'pinia';
import { installI18n } from '@/locales';
import { useProvidersStore } from '@/stores/providers';
import { useUiStore } from '@/stores/ui';
import { startModelCatalogAutoRefresh } from '@/composables/useModelCatalogAutoRefresh';
import AstaCard from '@/components/asta/AstaCard.vue';
import AstaShell from '@/components/asta/AstaShell.vue';
import ProvidersTab from '@/components/settings/tabs/ProvidersTab.vue';
import ToastStack from '@/components/shell/ToastStack.vue';
import UiErrorIndicator from '@/components/ui/UiErrorIndicator.vue';
import WorktreeDialog from '@/components/input/WorktreeDialog.vue';
import SoftwareUpdateDialog from '@/components/sidebar/SoftwareUpdateDialog.vue';
import { useDesktopUpdateStore } from '@/stores/desktopUpdate';
import '@/styles/base/_tokens.scss';
import '@/styles/base/_reset.scss';
import '@/components/settings/settings.scss';

const app = createApp({
  render() {
    if (location.hash === '#asta') return [h(ToastStack), h(AstaShell)];
    if (location.hash === '#card')
      return [
        h(ToastStack),
        h(AstaCard, {
          message: {
            id: 'demo',
            sequence: 1,
            created_at: 1,
            role: 'assistant',
            type: 'card',
            text: '',
            status: 'done',
            card: { type: 'schedule' }
          }
        })
      ];
    return [
      h(ToastStack),
      h(SoftwareUpdateDialog),
      h('div', { class: 'stg-scroll' }, [
        h('div', { class: 'stg-scroll-inner' }, [h(ProvidersTab)])
      ]),
      h('div', { id: 'edge', style: 'position:fixed;right:10px;top:350px' }, [
        h(UiErrorIndicator, { message: 'stored' })
      ]),
      h(WorktreeDialog, {
        open: location.hash === '#tree',
        conversationId: null,
        workspaceId: 'test',
        busy: false
      })
    ];
  }
});
app.use(createPinia());
installI18n(app);
app.mount('#app');
Object.assign(window, {
  providers: useProvidersStore(),
  ui: useUiStore(),
  updates: useDesktopUpdateStore(),
  startModelCatalogAutoRefresh
});
