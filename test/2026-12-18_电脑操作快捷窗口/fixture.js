import { createApp, h, nextTick } from 'vue';
import { createPinia, defineStore } from 'pinia';
import { useComputerStore } from '@/stores/computerUse';
import { useQuickDockStore } from '@/stores/quickDock';
import QuickDock from '@/components/chat/quickdock/QuickDock.vue';
import QuickMenu from '@/components/input/QuickMenu.vue';
import { setViewVisible } from '@/app/methods/ui/viewVisibility';

// The dock, desktop state, menu, creator, Pinia and transitions are production code.
// Only unrelated panels, other data sources and the desktop IPC reply are simulated.
const shared = defineStore('other', {
  state: () => ({
    currentConversationId: null,
    form: { quick_dock_auto_expand: true },
    loaded: true,
    isMobileViewport: false,
    subAgents: [],
    commands: [],
    targets: [],
    todoSyncSeq: 0
  }),
  actions: {
    async fetchCommands() {},
    async fetchSubAgents() {},
    async fetchStatus() {},
    refresh() {},
    closeWithQuickDock() {},
    reset() {}
  }
});
export {
  shared as useConversationStore,
  shared as useUiStore,
  shared as useBackgroundCommandStore,
  shared as useSubAgentStore,
  shared as useFileStore,
  shared as useWorkflowStore,
  shared as usePreviewStore,
  shared as useInputStore,
  shared as usePersonalizationStore,
  shared as useBrowserToolsStore
};
export const hasCachedQuickDockAutoExpand = () => true;
export const t = (key) => key;
export const displayFilePath = t,
  fileConversation = t,
  fileRequestUrl = t,
  downloadWorkspaceFile = t;
export default { render: () => null };

export function mount() {
  const pinia = createPinia();
  const other = shared(pinia),
    computer = useComputerStore(pinia),
    dock = useQuickDockStore(pinia);
  const events = [];
  for (const type of ['transitionstart', 'transitionend', 'animationstart', 'animationend']) {
    document.addEventListener(type, (event) => {
      if (event.target.matches('.quick-dock') && event.propertyName === 'width') events.push(type);
      if (event.target.matches('.cu-panel')) events.push(`${type}:${event.animationName}`);
    });
  }
  const empty = { enabled: true, pip: true, windows: [], displays: [] };
  let summary = empty;
  window.astrionComputer = {
    async manage(op, args) {
      if (op === 'summary') return summary;
      if (op === 'enabled' || op === 'pip') summary = { ...summary, [op]: args.value };
      if (op === 'create')
        summary = { ...summary, displays: [{ display_ref: 'd1', bounds: args }] };
      if (op === 'remove') summary = { ...summary, displays: [] };
      return { ok: true };
    }
  };
  const app = createApp({
    render: () => [
      h('main', { class: 'chat-container', style: 'flex:1;min-width:0' }),
      h(QuickDock, { hostMode: true }),
      h('div', { style: 'position:absolute;bottom:20px;left:12px' }, [
        h(QuickMenu, {
          open: true,
          isConnected: true,
          currentConversationId: other.currentConversationId,
          toolSettings: [],
          modelOptions: [],
          currentModelKey: '',
          toolCategoryIcon: t
        })
      ])
    ]
  });
  app.use(pinia);
  app.config.globalProperties.$t = t;
  app.mount('#fixture');
  window.fixture = {
    events,
    computer,
    dock,
    other,
    setViewVisible,
    async bind(id, initial = {}, remote = false) {
      summary = { ...empty, ...initial };
      other.currentConversationId = id;
      await computer.bind('workspace', id, remote);
      await nextTick();
    },
    async update(patch) {
      summary = { ...empty, ...patch };
      await computer.refresh();
      await nextTick();
    }
  };
}
