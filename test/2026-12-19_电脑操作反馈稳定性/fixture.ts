import { createApp, h, nextTick } from 'vue';
import { createPinia } from 'pinia';
import { installI18n, setLocale } from '@/locales';
import { useUiStore } from '@/stores/ui';
import { useComputerStore, type EventPacket } from '@/stores/computerUse';
import ComputerTab from '@/components/settings/tabs/ComputerTab.vue';
import SandboxDataAccess from '@/components/settings/tabs/SandboxDataAccess.vue';
import ComputerSurface from '@/components/computer-use/ComputerSurface.vue';
import ComputerPanel from '@/components/computer-use/ComputerPanel.vue';
import QuickMenu from '@/components/input/QuickMenu.vue';
import ToastStack from '@/components/shell/ToastStack.vue';
import '@/styles/base/_tokens.scss';
import '@/styles/base/_reset.scss';
import '@/components/settings/settings.scss';

const target = {
  window_ref: 'window-a',
  title: 'Test window',
  app: 'Test',
  bounds: { width: 640, height: 400 },
  taken: false
};
const state = {
  current: target.window_ref,
  summaryFailure: false,
  permissionFailure: false,
  privacyFailure: false,
  accessFailure: false,
  enabled: true,
  saved: false,
  granted: false,
  calls: [] as string[]
};
let listener: ((event: EventPacket) => void) | undefined;
const failed = (message: string) => ({ success: false, error: message });
const config = { enabled: true, scope: 'full', animation: true, clickEffect: 'rays', grants: [] };
window.astrionComputer = {
  listen(callback) {
    listener = callback;
    return () => {
      listener = undefined;
    };
  },
  async manage(op, args) {
    state.calls.push(op);
    if (op === 'permissions')
      return state.permissionFailure
        ? failed('preflight failed')
        : { accessibility: state.granted, screen_recording: true };
    if (op === 'privacy' && state.privacyFailure) return failed('panel failed');
    if (op === 'settings') return config;
    if (op === 'summary')
      return state.summaryFailure
        ? failed('summary failed')
        : {
            enabled: state.enabled,
            pip: true,
            current: state.current,
            windows: [{ ...target }],
            displays: []
          };
    if (op === 'takeover' || op === 'giveBack') target.taken = op === 'takeover';
    if (op === 'enabled') state.enabled = args?.value === true;
    return {};
  }
};
window.fetch = async (input, init) => {
  if (input !== '/api/sandbox/data-access') throw Error('unexpected request');
  if (state.accessFailure) return Response.json(failed('offline'), { status: 503 });
  if (init?.method === 'POST') state.saved = JSON.parse(String(init.body)).allowed;
  return Response.json({ success: true, saved: state.saved, effective: false });
};
const settings = location.hash === '#settings';
const app = createApp({
  render() {
    if (settings) return [h(ToastStack), h(ComputerTab, { active: true }), h(SandboxDataAccess)];
    return [
      h(ToastStack),
      h(ComputerSurface, { workspace: 'ws', conversation: 'c' }),
      useComputerStore().showDockCard ? h(ComputerPanel) : null,
      h('div', { style: 'position:fixed;bottom:8px;right:245px' }, [
        h(QuickMenu, {
          open: true,
          isConnected: true,
          currentConversationId: 'c',
          toolSettings: [],
          modelOptions: [],
          currentModelKey: '',
          toolCategoryIcon: () => '',
          uploading: false,
          streamingMessage: false,
          toolMenuOpen: false,
          toolSettingsLoading: false,
          settingsOpen: false,
          compressing: false
        })
      ])
    ];
  }
});
app.use(createPinia());
installI18n(app);
app.mount('#app');
const store = useComputerStore();
const ui = useUiStore();
Object.assign(window, {
  fixture: {
    state,
    target,
    store,
    ui,
    setLocale,
    async refresh() {
      await store.refresh();
      await nextTick();
    },
    async focus() {
      window.dispatchEvent(new Event('focus'));
      await nextTick();
    },
    frame(payload: Partial<EventPacket>) {
      listener?.({ key: store.key, type: 'frame', ref: target.window_ref, ...payload });
    },
    dismiss() {
      for (const toast of [...ui.toastQueue]) ui.dismissToast(toast.id);
    }
  }
});
