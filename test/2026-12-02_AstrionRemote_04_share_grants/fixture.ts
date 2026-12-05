/**
 * Isolated browser fixture for the two workspace-sharing entry points and the
 * remembered-grant list. It mounts the real production Vue components; all
 * network state lives in run.mjs and is intercepted by Playwright.
 */
import '@/utils/icons';
import { createApp, h } from 'vue';
import { createPinia } from 'pinia';
import { installI18n, setLocale } from '@/locales';
import { useUiStore } from '@/stores/ui';
import ConversationSidebar from '@/components/sidebar/ConversationSidebar.vue';
import RemoteDeviceSettings from '@/components/settings/tabs/RemoteDeviceSettings.vue';
import '@/styles/index.scss';
import '@/components/settings/settings.scss';
import './fixture.css';

const fixtureWindow = window as typeof window & {
  __fixture: { csrfCalls: number; ui?: ReturnType<typeof useUiStore> };
  ensureCsrfToken?: () => Promise<string>;
};

fixtureWindow.__fixture = { csrfCalls: 0 };
fixtureWindow.ensureCsrfToken = async () => {
  fixtureWindow.__fixture.csrfCalls += 1;
  return 'fixture-csrf';
};

setLocale('zh-CN');

const workspaces = [
  {
    workspace_id: 'ws-sidebar',
    label: '侧边栏工作区',
    path: '/fixture/ws-sidebar',
    running_task_count: 0
  },
  {
    workspace_id: 'ws-switcher',
    label: '切换器工作区',
    path: '/fixture/ws-switcher',
    running_task_count: 0
  },
  {
    workspace_id: 'ws-third',
    label: '第三工作区',
    path: '/fixture/ws-third',
    running_task_count: 0
  }
];

const Root = {
  setup() {
    return () =>
      h('main', { class: 'fixture-root' }, [
        h(
          'section',
          {
            class: 'fixture-pane fixture-sidebar-pane',
            'data-testid': 'sidebar-pane'
          },
          [
            h(ConversationSidebar, {
              chatMode: false,
              collapsed: false,
              showCollapseButton: false,
              showRefreshButton: false,
              hostWorkspaceEnabled: true,
              groupByWorkspace: true,
              workspaces,
              currentWorkspaceId: 'ws-sidebar',
              defaultWorkspaceId: 'ws-sidebar',
              workspaceKind: 'workspace',
              runningTasks: []
            })
          ]
        ),
        h(
          'section',
          {
            class: 'fixture-pane fixture-settings-pane',
            'data-testid': 'settings-pane'
          },
          [
            h('h1', { class: 'fixture-heading' }, '远程控制 / 已记住的连接授权'),
            h(RemoteDeviceSettings)
          ]
        )
      ]);
  }
};

const pinia = createPinia();
const app = createApp(Root);
app.use(pinia);
installI18n(app);
app.mount('#app');
fixtureWindow.__fixture.ui = useUiStore(pinia);
