import { computed, onBeforeUnmount, ref } from 'vue';
import { t } from '@/locales';
import { codexSyncWarning } from '@/utils/codexModelSync';
import { openExternal } from '@/utils/openExternal';
import { useUiStore } from '@/stores/ui';

/**
 * Codex OAuth 登录流程（浏览器授权 / 无头设备码）的唯一实现（同一组 /api/codex/login/* 端点）。
 *
 * 唯一使用方 = 「提供商」分区 openai-codex（auth=codex_oauth）条目的连接对话框
 * （CodexConnectDialog.vue）；Codex 分区（CodexTab.vue）只保留状态展示与
 * 高级管理（用量/重置/代理），不再内联登录 / 断开 / 刷新模型。
 */
export function useCodexLogin(
  options: { reconnectId?: string; onCompleted?: () => Promise<void> } = {}
) {
  const uiStore = useUiStore();
  const query = options.reconnectId ? `?account_id=${encodeURIComponent(options.reconnectId)}` : '';
  const busy = ref(false);
  const error = ref('');
  const loginFlow = ref<Record<string, any>>({ status: 'idle' });
  let pollTimer: ReturnType<typeof setInterval> | null = null;

  const flowStatus = computed<string>(() => loginFlow.value?.status || 'idle');
  const pending = computed(() => flowStatus.value === 'pending');
  const flowMode = computed<string>(() => loginFlow.value?.flow_mode || 'browser');
  const phase = computed<string>(() => loginFlow.value?.phase || '');
  const errorText = computed<string>(() => {
    const message = loginFlow.value?.error || error.value || '';
    return message === 'reconnect_account_mismatch'
      ? t('settings.codexReconnectMismatch')
      : message;
  });
  const userCode = computed<string>(() => loginFlow.value?.user_code || '');
  const verificationUri = computed<string>(() => loginFlow.value?.verification_uri || '');
  const devicePending = computed(() => pending.value && flowMode.value === 'device');
  /** 设备码流：后端后台线程正在请求授权码（点按钮后立即出现，替代静默等待） */
  const deviceStarting = computed(() => devicePending.value && phase.value === 'starting');
  /** 任一流程：用户已授权，后端正在换 token（可重试，可能持续数秒） */
  const exchanging = computed(() => pending.value && phase.value === 'exchanging');
  const refreshingModels = computed(() => pending.value && phase.value === 'refreshing_models');
  const modelsSyncWarning = computed(() =>
    loginFlow.value.models_refresh_failed ? codexSyncWarning(loginFlow.value.models_fallback) : ''
  );

  const stopPolling = () => {
    if (pollTimer) {
      clearInterval(pollTimer);
      pollTimer = null;
    }
  };

  const startPolling = () => {
    stopPolling();
    let polling = false;
    pollTimer = setInterval(async () => {
      if (polling) return;
      polling = true;
      const timer = pollTimer;
      try {
        const resp = await fetch('/api/codex/login/poll', { cache: 'no-store' });
        const data = await resp.json();
        if (pollTimer !== timer) return;
        const flow = data?.status;
        if (flow && flow !== 'pending') {
          stopPolling();
          if (flow === 'completed') {
            loginFlow.value = { ...data, status: 'pending', phase: 'refreshing_models' };
            await options.onCompleted?.();
          }
          loginFlow.value = data;
        } else {
          loginFlow.value = { ...loginFlow.value, ...data };
        }
      } catch {
        /* 轮询失败下轮再说 */
      } finally {
        polling = false;
      }
    }, 1500);
  };

  /** 浏览器授权：打开授权页 + 开始轮询（已有设备码流程时直接展示其状态） */
  const startBrowserLogin = async () => {
    busy.value = true;
    error.value = '';
    loginFlow.value = { status: 'idle' };
    try {
      const resp = await fetch(`/api/codex/login/start${query}`, { method: 'POST' });
      const data = await resp.json();
      if (!data?.success) {
        // 同时只允许一个登录流程：409 login_in_progress 明确提示，不静默接管别人的登录
        error.value =
          data?.error === 'login_in_progress'
            ? t('personalization.codexLoginInProgress')
            : data?.error || t('personalization.codexLoginStartFailed');
        return;
      }
      if (data.flow_mode === 'device') {
        // 两流互斥：已有设备码流程进行中，直接展示其状态，不开浏览器
        loginFlow.value = data;
        startPolling();
        return;
      }
      if (!data?.authorize_url) {
        error.value = data?.error || t('personalization.codexLoginStartFailed');
        return;
      }
      // 桌面壳里 window.open 不可用（静默失败），统一走 openExternal
      // （桌面 → /api/system/open-external 调系统浏览器；网页 → window.open）
      void openExternal(data.authorize_url);
      loginFlow.value = { status: 'pending', flow_mode: 'browser' };
      startPolling();
    } catch (e: any) {
      error.value = String(e?.message || e);
    } finally {
      busy.value = false;
    }
  };

  /** 无头设备码：不自动打开授权页，拿到码后由用户手动「打开授权页」 */
  const startDeviceLogin = async () => {
    busy.value = true;
    error.value = '';
    loginFlow.value = { status: 'idle' };
    try {
      const resp = await fetch(`/api/codex/login/device/start${query}`, { method: 'POST' });
      const data = await resp.json();
      if (!data?.success) {
        error.value =
          data?.error === 'login_in_progress'
            ? t('personalization.codexLoginInProgress')
            : data?.error || t('personalization.codexLoginStartFailed');
        return;
      }
      loginFlow.value = data;
      startPolling();
    } catch (e: any) {
      error.value = String(e?.message || e);
    } finally {
      busy.value = false;
    }
  };

  const cancelLogin = async () => {
    stopPolling();
    try {
      const response = await fetch('/api/codex/login/cancel', { method: 'POST' });
      const state = await response.json();
      if (state.status === 'pending' || state.status === 'completed') {
        startPolling();
        return;
      }
    } catch {
      /* ignore */
    }
    loginFlow.value = { status: 'idle' };
  };

  const openDevicePage = () => {
    if (verificationUri.value) {
      void openExternal(verificationUri.value);
    }
  };

  const copyUserCode = async () => {
    try {
      await navigator.clipboard.writeText(userCode.value);
      uiStore.pushToast({ message: t('common.copied'), type: 'success' });
    } catch {
      uiStore.pushToast({ message: t('common.copyFailed'), type: 'error' });
    }
  };

  onBeforeUnmount(stopPolling);

  return {
    busy,
    error,
    pending,
    flowMode,
    devicePending,
    deviceStarting,
    exchanging,
    refreshingModels,
    modelsSyncWarning,
    errorText,
    userCode,
    verificationUri,
    startBrowserLogin,
    startDeviceLogin,
    cancelLogin,
    openDevicePage,
    copyUserCode
  };
}
