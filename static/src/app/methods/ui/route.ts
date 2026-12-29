// @ts-nocheck
import { browserLocation } from '@/utils/browserLocation';
import { t } from '@/locales';
import { useConversationTabsStore } from '../../../stores/conversationTabs';
import { usePersonalizationStore } from '../../../stores/personalization';
import { conversationViewEpoch, ownsConversationSession } from '../conversation/session';
import { prepareInitialWorkspaceIdentity } from './workspaceStartup';

async function restoreRouteDraft(host, reason) {
  const epoch = conversationViewEpoch(host);
  try {
    return await host.restoreComposerDraftState(reason);
  } catch (error) {
    if (conversationViewEpoch(host) !== epoch) return { superseded: true };
    host.uiPushToast?.({
      title: t('appUi.fetchInputDraftFailed'),
      message: String(error?.message || error),
      type: 'error'
    });
    return { success: false, error: String(error?.message || error) };
  }
}

export const routeMethods = {
  async bootstrapRoute() {
    let path = browserLocation.pathname.replace(/^\/+|\/+$/g, '');
    const independent = this.isConversationIndependentRoute();
    const explicitNew = this.isExplicitNewConversationRoute();
    const blankRoute = !path || explicitNew || independent;
    if (blankRoute) this.leaveConversationView();
    if (explicitNew) this.refreshBlankHeroState();
    if (independent) {
      if (path === 'workflow') {
        history.replaceState({}, '', '/workflows');
        path = 'workflows';
      }
      if (path === 'settings' || path.startsWith('settings/')) this.settingsRoute = path;
      else if (path === 'git') this.gitRoute = path;
      else if (path === 'schedules') this.schedulesRoute = path;
      else if (path === 'asta') this.astaRoute = path;
      else this.workflowDemoRoute = path;
      this.initialRouteResolved = true;
      if (path !== 'git') return;
    }
    const convId = blankRoute ? null : path.startsWith('conv_') ? path : `conv_${path}`;
    const session = convId
      ? this.beginConversationView(convId, this.currentHostWorkspaceId || '')
      : undefined;
    if (session) {
      const personalization = usePersonalizationStore();
      if (!personalization.loaded && !personalization.loading) {
        void personalization.fetchPersonalization();
      }
    }
    const epoch = conversationViewEpoch(this);
    const owns = () =>
      session ? ownsConversationSession(this, session) : conversationViewEpoch(this) === epoch;
    // 桌面视图：先确认壳层身份（legacy 兜底页会被降级为网页行为），再按 URL 启动。
    try {
      const { useConversationTabsStore } = await import('../../../stores/conversationTabs');
      const tabsStore = useConversationTabsStore();
      if (tabsStore.enabled) {
        await tabsStore.hydrate();
      }
    } catch (_tabsErr) {
      // 恢复失败不阻断路由
    }
    if (!owns()) return { success: false, superseded: true };
    try {
      const ready = await prepareInitialWorkspaceIdentity(this, owns);
      if (!owns() || ready.superseded) return { success: false, superseded: true };
      if (ready.code === 'no_workspace') {
        this.initialRouteResolved = true;
        this.leaveConversationView();
        return ready;
      }
      if (session) session.workspaceId = this.currentHostWorkspaceId;
    } catch (error) {
      if (!owns()) return { success: false, superseded: true };
      this.initialRouteResolved = true;
      if (session) return this.failConversationOpening(error);
      this.leaveConversationView();
      this.uiPushToast?.({
        title: t('appMessages.loadConversationErrorTitle'),
        message: String(error?.message || error),
        type: 'error'
      });
      return { success: false, error: String(error?.message || error) };
    }
    if (independent) return;
    this.currentConversationTitle = '';
    this.conversationTitleWaitUntil = 0;
    if (!path || explicitNew) {
      this.currentConversationId = null;
      this.currentConversationTitle = t('common.newConversation');
      this.logMessageState('bootstrapRoute:clear-messages-for-new');
      this.messages = [];
      this.initialRouteResolved = true;
      this.refreshBlankHeroState();
      if (!owns()) return { success: false, superseded: true };
      try {
        await this.loadNewConversationSettings();
      } catch (error) {
        if (!owns()) return { success: false, superseded: true };
        this.uiPushToast?.({
          title: t('appMessages.loadConversationErrorTitle'),
          message: String(error?.message || error),
          type: 'error'
        });
      }
      if (!owns()) return { success: false, superseded: true };
      await restoreRouteDraft(this, 'bootstrap-route:new');
      return;
    }

    let result;
    try {
      // 统一加载协议：一次 bootstrap 拿元数据+历史+运行状态（纯只读，不切换后端上下文）
      result = await this.enterConversation(convId, {
        source: 'refresh',
        session,
        workspaceId: this.currentHostWorkspaceId || '',
        urlMode: 'replace'
      });
    } catch (error) {
      if (!owns()) return { success: false, superseded: true };
      return this.failConversationOpening(error);
    }
    if (!owns() || result.superseded) return { success: false, superseded: true };
    this.initialRouteResolved = true;
    if (result.migrationRequired) return result;
    if (!result.success) return this.failConversationOpening(result.error);
    this.fetchConversationTokenStatistics();
    this.updateCurrentContextTokens();
    await restoreRouteDraft(this, 'bootstrap-route:conversation');
    if (this.currentConversationId) {
      this.fetchPendingUserQuestions?.();
    }
  },
  failConversationOpening(error) {
    const message = String(error?.message || error || 'load_failed');
    this.leaveConversationView();
    this.initialRouteResolved = true;
    this.conversationOpeningFailed = true;
    const tabs = useConversationTabsStore();
    if (tabs.enabled) void tabs.failView(message).catch(() => {});
    return { success: false, error: message };
  },
  handlePopState(event) {
    const state = event.state || {};
    const convId = state.conversationId;
    if (!convId) {
      const workspaceId =
        new URLSearchParams(browserLocation.search).get('workspace_id') ||
        this.currentHostWorkspaceId;
      return this.enterNewConversationPage({ workspaceId });
    }
    this.handleSelectWorkspaceConversation({
      conversationId: String(convId || ''),
      workspaceId: String(state.workspaceId || this.currentHostWorkspaceId || '')
    });
  },
  refreshCurrentPage() {
    if (typeof window === 'undefined') {
      return;
    }
    this.persistComposerDraftNow({
      reason: 'refresh-page',
      force: true,
      keepalive: true
    })
      .catch(() => {})
      .finally(() => {
        browserLocation.reload();
      });
  },
  isExplicitNewConversationRoute() {
    const normalizedPath = browserLocation.pathname.replace(/^\/+|\/+$/g, '');
    // 多智能体旧路由在 bootstrapRoute 已被重定向到 /new，这里只判裸新建路由
    return normalizedPath === 'new';
  },
  /**
   * 当前 URL 是否为独立于对话体系的全屏路由（当前：/workflows、/workflow/*、/settings、/settings/*）。
   * 与 isExplicitNewConversationRoute 一样直接读 location.pathname，不依赖
   * bootstrap 阶段写入的状态字段，任意时机调用结果都正确。
   * 对话体系的自动恢复/广播接管/任务接管/URL 写回在这些路由下必须全部禁用，
   * 这是唯一判定入口，新增同类路由（全屏独立页）时在此登记。
   */
  isConversationIndependentRoute() {
    const normalizedPath = browserLocation.pathname.replace(/^\/+|\/+$/g, '');
    return (
      normalizedPath === 'asta' ||
      normalizedPath === 'git' ||
      normalizedPath === 'schedules' ||
      normalizedPath === 'workflows' ||
      normalizedPath === 'workflow' ||
      normalizedPath.startsWith('workflow/') ||
      normalizedPath === 'settings' ||
      normalizedPath.startsWith('settings/')
    );
  },
  openAstaPage() {
    if (useConversationTabsStore().enabled) return this.openDesktopPage('/asta');
    this.leaveConversationView();
    browserLocation.assign('/asta');
  },
  navigateFromAsta(target) {
    if (target.route) {
      browserLocation.assign(target.route);
      return;
    }
    if (target.workspaceId && target.conversationId)
      browserLocation.assign(
        '/' + target.conversationId + '?workspace_id=' + encodeURIComponent(target.workspaceId)
      );
  },
  openSchedulesPage() {
    if (useConversationTabsStore().enabled) return this.openDesktopPage('/schedules');
    this.leaveConversationView();
    browserLocation.assign('/schedules');
  },
  openWorkflowsPage() {
    if (useConversationTabsStore().enabled) return this.openDesktopPage('/workflows');
    this.leaveConversationView();
    browserLocation.assign('/workflows');
  },
  openGitPage() {
    const workspaceId = this.currentHostWorkspaceId;
    if (!workspaceId) {
      this.uiPushToast?.({
        message: t('git.workspaceRequired'),
        type: 'warning'
      });
      return;
    }
    if (useConversationTabsStore().enabled)
      return this.openDesktopPage(`/git?workspace_id=${encodeURIComponent(workspaceId)}`);
    this.leaveConversationView();
    browserLocation.assign(`/git?workspace_id=${encodeURIComponent(workspaceId)}`);
  },
  closeGitPage() {
    const workspaceId = this.currentHostWorkspaceId;
    this.closeSettingsPage(
      workspaceId ? `/new?workspace_id=${encodeURIComponent(workspaceId)}` : '/new'
    );
  },
  openSettingsPage() {
    if (useConversationTabsStore().enabled) return this.openDesktopPage('/settings');
    this.leaveConversationView();
    browserLocation.assign('/settings');
  },
  closeSettingsPage(fallback = '/new') {
    // 桌面：页面标签常驻，「返回」= 激活 opener（否则右侧/左侧相邻），不关闭页面标签。
    if (useConversationTabsStore().enabled) return this.leaveDesktopPage();
    if (new URLSearchParams(browserLocation.search).get('from') === 'chat') {
      browserLocation.assign('/chat/new');
      return;
    }
    browserLocation.assign(typeof fallback === 'string' ? fallback : '/new');
  },
  stripConversationPrefix(conversationId) {
    if (!conversationId) return '';
    return conversationId.startsWith('conv_') ? conversationId.slice(5) : conversationId;
  }
};
