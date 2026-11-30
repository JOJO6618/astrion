import { ref, computed, watch, onBeforeUnmount, provide } from 'vue';
import type { Ref } from 'vue';
import { storeToRefs } from 'pinia';
import { usePersonalizationStore } from '@/stores/personalization';
import type { ReviewAgentKey, ReviewAgentSetting } from '@/stores/personalization';
import { useUiStore } from '@/stores/ui';
import { usePolicyStore } from '@/stores/policy';
import { useModelStore } from '@/stores/model';
import { useSettingsStore, type SettingsSection } from '@/stores/settings';
import { useTheme } from '@/utils/theme';
import type { ThemeKey } from '@/utils/theme';
import { t, currentLocale, useLocale } from '@/locales';
import type { LocaleKey } from '@/locales';
import { useSubAgentSettings } from './useSubAgentSettings';

const PERSONALIZATION_CONTEXT_KEY = 'personalizationContext';

export function usePersonalizationContext(activeSection: Ref<SettingsSection>) {
  const personalization = usePersonalizationStore();
  const uiStore = useUiStore();
  const settingsStore = useSettingsStore();
  const {
    loading,
    form,
    saving,
    toggleUpdating,
    toolCategories,
    toolLoadingRegistry,
    skillsCatalog,
    recentConversationsPromptLimitRange,
    projectMemoryInjectLimitMin,
    experiments
  } = storeToRefs(personalization);

  // ---- 目标模式设置辅助 ----
  const goalTokenLimitEnabled = computed(
    () => typeof form.value.goal_max_tokens === 'number' && form.value.goal_max_tokens > 0
  );

  const clampGoalMaxTurns = (raw: any): number => {
    const n = Math.round(Number(raw));
    if (!Number.isFinite(n)) return 5;
    return Math.min(100, Math.max(1, n));
  };

  const clampGoalMaxTokens = (raw: any): number => {
    const n = Math.round(Number(raw));
    if (!Number.isFinite(n)) return 100000;
    return Math.min(100000000, Math.max(1000, n));
  };

  const toggleGoalTokenLimit = (enabled: boolean) => {
    personalization.updateField({
      key: 'goal_max_tokens',
      value: enabled ? form.value.goal_max_tokens || 100000 : null
    });
  };

  // ---- 管理员判定（统一走 settings store） ----
  const isAdmin = computed(() => settingsStore.isAdmin);

  onBeforeUnmount(() => {
    void personalization.flushAutoSave();
  });

  // 切换分区时立即发出积压的自动保存。
  watch(activeSection, () => {
    void personalization.flushAutoSave();
  });

  type RunModeValue = 'fast' | 'thinking' | null;
  type ReasoningEffortValue = 'low' | 'medium' | 'high' | 'xhigh' | 'max' | null;
  type PermissionModeValue = 'readonly' | 'approval' | 'auto_approval' | 'unrestricted';
  type CompressionField =
    | 'shallow_compress_trigger_tokens'
    | 'shallow_compress_keep_recent_tools'
    | 'shallow_compress_keep_user_turn_tools'
    | 'shallow_compress_max_replace_per_round'
    | 'shallow_compress_trigger_tool_calls_interval'
    | 'deep_compress_trigger_tokens';

  const runModeOptions: Array<{
    id: string;
    labelKey: string;
    descKey: string;
    value: RunModeValue;
  }> = [
    {
      id: 'fast',
      labelKey: 'personalization.runModeFast',
      descKey: 'personalization.runModeFastDesc',
      value: 'fast'
    },
    {
      id: 'thinking',
      labelKey: 'personalization.runModeThinking',
      descKey: 'personalization.runModeThinkingDesc',
      value: 'thinking'
    }
  ];

  const reasoningEffortOptions: Array<{
    id: string;
    labelKey: string;
    descKey: string;
    value: ReasoningEffortValue;
  }> = [
    {
      id: 'default',
      labelKey: 'personalization.effortDefault',
      descKey: 'personalization.effortDefaultDesc',
      value: null
    },
    {
      id: 'low',
      labelKey: 'personalization.effortLow',
      descKey: 'personalization.effortLowDesc',
      value: 'low'
    },
    {
      id: 'medium',
      labelKey: 'personalization.effortMedium',
      descKey: 'personalization.effortMediumDesc',
      value: 'medium'
    },
    {
      id: 'high',
      labelKey: 'personalization.effortHigh',
      descKey: 'personalization.effortHighDesc',
      value: 'high'
    },
    {
      id: 'xhigh',
      labelKey: 'personalization.effortXhigh',
      descKey: 'personalization.effortXhighDesc',
      value: 'xhigh'
    },
    {
      id: 'max',
      labelKey: 'personalization.effortMax',
      descKey: 'personalization.effortMaxDesc',
      value: 'max'
    }
  ];

  const permissionModeOptions: Array<{
    id: PermissionModeValue;
    labelKey: string;
    descKey: string;
  }> = [
    {
      id: 'readonly',
      labelKey: 'personalization.permissionReadonly',
      descKey: 'personalization.permissionReadonlyDesc'
    },
    {
      id: 'approval',
      labelKey: 'personalization.permissionApproval',
      descKey: 'personalization.permissionApprovalDesc'
    },
    {
      id: 'auto_approval',
      labelKey: 'personalization.permissionAutoApproval',
      descKey: 'personalization.permissionAutoApprovalDesc'
    },
    {
      id: 'unrestricted',
      labelKey: 'personalization.permissionUnrestricted',
      descKey: 'personalization.permissionUnrestrictedDesc'
    }
  ];
  const permissionDescKey = (option: { descKey: string }) => option.descKey;
  const wsDescKey = (key: string) => key;

  type WorkModeValue = 'plan' | 'ask' | 'execute';
  const workModeOptions: Array<{
    id: WorkModeValue;
    labelKey: string;
    descKey: string;
  }> = [
    {
      id: 'plan',
      labelKey: 'personalization.workModePlan',
      descKey: 'personalization.workModePlanDesc'
    },
    {
      id: 'ask',
      labelKey: 'personalization.workModeAsk',
      descKey: 'personalization.workModeAskDesc'
    },
    {
      id: 'execute',
      labelKey: 'personalization.workModeExecute',
      descKey: 'personalization.workModeExecuteDesc'
    }
  ];

  const policyStore = usePolicyStore();
  const modelStore = useModelStore();

  const filteredModelOptions = computed(() => {
    void currentLocale.value;
    return (modelStore.models || []).map((opt: any) => {
      const multimodal = String(opt.multimodal || 'none');
      return {
        id: opt.key,
        value: opt.key,
        key: opt.key,
        label: opt.label,
        desc: opt.description || '',
        providerId: opt.providerId || undefined,
        providerName: opt.providerName || undefined,
        badge:
          multimodal === 'image,video'
            ? t('personalization.badgeTextOnly')
            : opt.thinkingOnly
              ? t('personalization.badgeThinking')
              : undefined,
        thinkingOnly: !!opt.thinkingOnly,
        fastOnly: !!opt.fastOnly,
        disabled: policyStore.disabledModelSet.has(opt.key)
      };
    });
  });

  const imageCompressionOptions = [
    {
      id: 'original',
      labelKey: 'personalization.imageOriginal',
      descKey: 'personalization.imageOriginalDesc'
    },
    {
      id: '1080p',
      labelKey: 'personalization.image1080p',
      descKey: 'personalization.image1080pDesc'
    },
    { id: '720p', labelKey: 'personalization.image720p', descKey: 'personalization.image720pDesc' },
    { id: '540p', labelKey: 'personalization.image540p', descKey: 'personalization.image540pDesc' }
  ] as const;

  const defaultModelLabel = computed(() => {
    void currentLocale.value;
    return (
      filteredModelOptions.value.find((option: any) => option.value === form.value.default_model)
        ?.label || t('common.unset')
    );
  });

  const runModeLabel = computed(() => {
    void currentLocale.value;
    const found = runModeOptions.find((option) => isRunModeActive(option.value));
    return found ? t(found.labelKey) : t('common.unset');
  });

  const isEffortActive = (value: ReasoningEffortValue) => {
    if (value === null) {
      return !form.value.default_reasoning_effort;
    }
    return form.value.default_reasoning_effort === value;
  };

  const reasoningEffortLabel = computed(() => {
    void currentLocale.value;
    const found = reasoningEffortOptions.find((option) => isEffortActive(option.value));
    return found ? t(found.labelKey) : t('personalization.effortDefault');
  });

  const selectDefaultReasoningEffort = (value: ReasoningEffortValue) => {
    personalization.setDefaultReasoningEffort(value);
  };

  const permissionModeLabel = computed(() => {
    void currentLocale.value;
    const found = permissionModeOptions.find(
      (option) => option.id === form.value.default_permission_mode
    );
    return found ? t(found.labelKey) : t('common.unset');
  });

  const workModeLabel = computed(() => {
    void currentLocale.value;
    const found = workModeOptions.find((option) => option.id === form.value.default_work_mode);
    return found ? t(found.labelKey) : t('common.unset');
  });

  const versioningBackupModeLabel = computed(() => {
    void currentLocale.value;
    if (form.value.versioning_backup_mode === 'full') return t('personalization.fullBackup');
    return t('personalization.shallowBackup');
  });

  const imageCompressionLabel = computed(() => {
    void currentLocale.value;
    const found = imageCompressionOptions.find(
      (option) => option.id === form.value.image_compression
    );
    return found ? t(found.labelKey) : t('common.unset');
  });

  const currentBlockDisplayMode = computed(() => experiments.value.blockDisplayMode);

  const stackedHideBorders = computed(() => form.value.stacked_hide_borders);
  const minimalExpandHeightLimited = computed(() => form.value.minimal_expand_height_limited);

  const blockDisplayLabel = computed(() => {
    void currentLocale.value;
    const found = blockDisplayOptions.find(
      (option) => option.value === currentBlockDisplayMode.value
    );
    return found ? t(found.labelKey) : t('personalization.blockDisplayStacked');
  });

  const currentCompactMessageDisplay = computed(() => form.value.compact_message_display || 'full');

  const compactMessageDisplayLabel = computed(() => {
    void currentLocale.value;
    const found = compactMessageDisplayOptions.find(
      (option) => option.value === currentCompactMessageDisplay.value
    );
    return found ? t(found.labelKey) : t('personalization.compactMessageFull');
  });

  // ----- 子智能体管理 -----
  const {
    subAgentMaxInstances,
    subAgentCompressThreshold,
    subAgentSettingsSaving,
    subAgentSettingsLoading,
    subAgentSettingsLoaded,
    subAgentSettingsError,
    loadSubAgentSettings,
    saveSubAgentSettings
  } = useSubAgentSettings();
  const subAgentModels = ref<any[]>([]);

  const loadSubAgentModels = async () => {
    try {
      const resp = await fetch('/api/sub_agents/models', { credentials: 'same-origin' });
      const data = await resp.json();
      if (data.success) {
        subAgentModels.value = data.models || [];
      }
    } catch (e) {
      // 静默处理
    }
  };

  // ----- 审核智能体（模型与运行参数统一配置，模型库复用子智能体模型列表） -----
  const reviewAgentDefs: Array<{ key: ReviewAgentKey; nameKey: string; descKey: string }> = [
    {
      key: 'auto_approval',
      nameKey: 'personalization.reviewAgentAutoApproval',
      descKey: 'personalization.reviewAgentAutoApprovalDesc'
    },
    {
      key: 'goal_review',
      nameKey: 'personalization.reviewAgentGoalReview',
      descKey: 'personalization.reviewAgentGoalReviewDesc'
    },
    {
      key: 'workflow_review',
      nameKey: 'personalization.reviewAgentWorkflowReview',
      descKey: 'personalization.reviewAgentWorkflowReviewDesc'
    }
  ];

  const reviewAgentOf = (key: ReviewAgentKey): ReviewAgentSetting => {
    const agents = (form.value as any).review_agents;
    return (
      agents?.[key] || {
        model: '',
        max_rounds: 10
      }
    );
  };

  const updateReviewAgent = (key: ReviewAgentKey, patch: Partial<ReviewAgentSetting>) => {
    const agents = { ...((form.value as any).review_agents || {}) };
    agents[key] = { ...reviewAgentOf(key), ...patch };
    personalization.updateField({ key: 'review_agents', value: agents });
  };

  const updateReviewAgentInt = (
    key: ReviewAgentKey,
    field: 'max_rounds',
    raw: string,
    lo: number,
    hi: number
  ) => {
    const parsed = parseInt(raw, 10);
    if (!Number.isFinite(parsed)) return;
    updateReviewAgent(key, { [field]: Math.max(lo, Math.min(parsed, hi)) });
  };

  // 切到分区时按需加载该分区使用的子智能体设置与模型。
  watch(
    activeSection,
    (section) => {
      if (section === 'sub-agents') {
        void loadSubAgentSettings();
      }
      if (['sub-agents', 'review-agents', 'model-pref', 'general'].includes(section)) {
        void loadSubAgentModels();
      }
    },
    { immediate: true }
  );

  const isRunModeActive = (value: RunModeValue) => {
    if (value === null) {
      return !form.value.default_run_mode;
    }
    return form.value.default_run_mode === value;
  };

  const setDefaultRunMode = (value: RunModeValue) => {
    if (checkModeModelConflict(value, form.value.default_model)) {
      return;
    }
    personalization.setDefaultRunMode(value);
  };

  const setDefaultModel = (value: string) => {
    if (policyStore.disabledModelSet.has(value)) {
      uiStore.pushToast({
        title: t('personalization.modelDisabledTitle'),
        message: t('personalization.modelDisabledMessage'),
        type: 'warning'
      });
      return;
    }
    if (checkModeModelConflict(form.value.default_run_mode, value)) {
      return;
    }
    personalization.setDefaultModel(value);
  };

  const setDefaultPermissionMode = (value: PermissionModeValue) => {
    personalization.setDefaultPermissionMode(value);
  };

  const selectDefaultModel = (value: string) => {
    setDefaultModel(value);
  };

  const selectDefaultRunMode = (value: RunModeValue) => {
    setDefaultRunMode(value);
  };

  const selectDefaultPermissionMode = (value: PermissionModeValue) => {
    setDefaultPermissionMode(value);
  };

  const selectDefaultWorkMode = (value: WorkModeValue) => {
    personalization.setDefaultWorkMode(value);
  };

  const selectVersioningBackupMode = (value: 'shallow' | 'full') => {
    personalization.setVersioningBackupMode(value);
  };

  const selectImageCompression = (value: (typeof imageCompressionOptions)[number]['id']) => {
    personalization.setImageCompression(value);
  };

  const selectBlockDisplayMode = (mode: 'traditional' | 'stacked' | 'minimal') => {
    handleBlockDisplayModeChange(mode);
  };

  const checkModeModelConflict = (mode: RunModeValue, model: string | null): boolean => {
    const found = (filteredModelOptions.value || []).find((item: any) => item.value === model);
    const warnings: string[] = [];
    if (found?.thinkingOnly && mode && mode !== 'thinking') {
      warnings.push(t('personalization.modelThinkingOnlyWarning', { label: found.label }));
    }
    if (found?.fastOnly && mode && mode !== 'fast') {
      warnings.push(t('personalization.modelFastOnlyWarning', { label: found.label }));
    }
    if (warnings.length) {
      uiStore.pushToast({
        title: t('personalization.modelModeConflictTitle'),
        message: warnings.join(' '),
        type: 'warning',
        duration: 6000
      });
      return true;
    }
    return false;
  };

  const handleRecentConversationsPromptLimitInput = (event: Event) => {
    const target = event.target as HTMLInputElement | null;
    if (!target) {
      return;
    }
    personalization.updateField({
      key: 'recent_conversations_prompt_limit',
      value: target.value
    });
  };

  const commitRecentConversationsPromptLimitInput = (event: Event) => {
    const target = event.target as HTMLInputElement | null;
    if (!target || !target.value) {
      personalization.setRecentConversationsPromptLimit(null);
      return;
    }
    const parsed = Number(target.value);
    personalization.setRecentConversationsPromptLimit(Number.isNaN(parsed) ? null : parsed);
  };

  const restoreRecentConversationsPromptLimit = () => {
    personalization.setRecentConversationsPromptLimit(null);
  };

  const handleProjectMemoryInjectLimitInput = (event: Event) => {
    const target = event.target as HTMLInputElement | null;
    if (!target) {
      return;
    }
    personalization.updateField({
      key: 'project_memory_inject_limit',
      value: target.value
    });
  };

  const commitProjectMemoryInjectLimitInput = (event: Event) => {
    const target = event.target as HTMLInputElement | null;
    if (!target || !target.value) {
      // 留空 = 无上限
      personalization.setProjectMemoryInjectLimit(null);
      return;
    }
    const parsed = Number(target.value);
    personalization.setProjectMemoryInjectLimit(Number.isNaN(parsed) ? null : parsed);
  };

  const restoreProjectMemoryInjectLimit = () => {
    personalization.restoreProjectMemoryInjectLimit();
  };

  const handleCompressionNumberInput = (key: CompressionField, event: Event) => {
    const target = event.target as HTMLInputElement | null;
    if (!target || !target.value) {
      personalization.updateField({ key, value: null });
      return;
    }
    const parsed = Number(target.value);
    if (!Number.isFinite(parsed)) {
      personalization.updateField({ key, value: null });
      return;
    }
    personalization.updateField({ key, value: Math.round(parsed) });
  };

  const restoreCompressionDefaults = () => {
    personalization.updateField({ key: 'shallow_compress_trigger_tokens', value: null });
    personalization.updateField({ key: 'shallow_compress_keep_recent_tools', value: null });
    personalization.updateField({ key: 'shallow_compress_max_replace_per_round', value: null });
    personalization.updateField({
      key: 'shallow_compress_trigger_tool_calls_interval',
      value: null
    });
    personalization.updateField({ key: 'deep_compress_trigger_tokens', value: null });
  };

  const toggleCategory = (categoryId: string) => {
    personalization.toggleDefaultToolCategory(categoryId);
  };

  const blockDisplayOptions = [
    {
      id: 'traditional',
      labelKey: 'personalization.blockDisplayTraditional',
      descKey: 'personalization.blockDisplayTraditionalDesc',
      value: 'traditional' as const
    },
    {
      id: 'stacked',
      labelKey: 'personalization.blockDisplayStacked',
      descKey: 'personalization.blockDisplayStackedDesc',
      value: 'stacked' as const,
      badgeKey: 'personalization.badgeRecommended'
    },
    {
      id: 'minimal',
      labelKey: 'personalization.blockDisplayMinimal',
      descKey: 'personalization.blockDisplayMinimalDesc',
      value: 'minimal' as const,
      badgeKey: 'personalization.badgeNew'
    }
  ];

  const handleBlockDisplayModeChange = (mode: 'traditional' | 'stacked' | 'minimal') => {
    personalization.setBlockDisplayMode(mode);
  };

  const handleStackedHideBordersChange = (event: Event) => {
    const target = event.target as HTMLInputElement;
    personalization.updateField({
      key: 'stacked_hide_borders',
      value: target.checked
    });
  };

  const handleMinimalExpandHeightLimitedChange = (event: Event) => {
    const target = event.target as HTMLInputElement;
    personalization.updateField({
      key: 'minimal_expand_height_limited',
      value: target.checked
    });
  };

  const compactMessageDisplayOptions = [
    {
      id: 'full',
      labelKey: 'personalization.compactMessageFull',
      descKey: 'personalization.compactMessageFullDesc',
      value: 'full' as const
    },
    {
      id: 'brief',
      labelKey: 'personalization.compactMessageBrief',
      descKey: 'personalization.compactMessageBriefDesc',
      value: 'brief' as const
    },
    {
      id: 'hidden',
      labelKey: 'personalization.compactMessageHidden',
      descKey: 'personalization.compactMessageHiddenDesc',
      value: 'hidden' as const
    }
  ];

  const selectCompactMessageDisplay = (mode: 'full' | 'brief' | 'hidden') => {
    personalization.setCompactMessageDisplay(mode);
  };

  // ===== 主题切换 =====
  const { setTheme, loadTheme } = useTheme();
  const themeOptions: Array<{
    id: ThemeKey;
    labelKey: string;
    descKey: string;
    swatches: string[];
  }> = [
    {
      id: 'classic',
      labelKey: 'personalization.themeClassic',
      descKey: 'personalization.themeClassicDesc',
      swatches: ['#eeece2', '#f7f3ea', '#da7756']
    },
    {
      id: 'light',
      labelKey: 'personalization.themeLight',
      descKey: 'personalization.themeLightDesc',
      swatches: ['#ffffff', '#f7f7f8', '#6b7280']
    },
    {
      id: 'dark',
      labelKey: 'personalization.themeDark',
      descKey: 'personalization.themeDarkDesc',
      swatches: ['#1a1a1a', '#2a2a2a', '#3a3a3a']
    }
  ];

  const activeTheme = ref<ThemeKey>(loadTheme());

  const themeLabel = computed(() => {
    void currentLocale.value;
    const found = themeOptions.find((option) => option.id === activeTheme.value);
    return found ? t(found.labelKey) : t('personalization.themeClassic');
  });

  // 监听store中的theme变化，同步到activeTheme（用于从后端加载主题后更新UI）
  watch(
    () => personalization.form.theme,
    (newTheme) => {
      if (newTheme && newTheme !== activeTheme.value) {
        activeTheme.value = newTheme as ThemeKey;
        setTheme(newTheme as ThemeKey);
      }
    },
    { immediate: true }
  );

  const selectThemeOption = (theme: ThemeKey) => {
    applyThemeOption(theme);
  };

  // ===== 界面语言切换 =====
  const { locale, setLocale } = useLocale();
  const localeOptions: Array<{ id: LocaleKey; labelKey: string; descKey: string }> = [
    {
      id: 'zh-CN',
      labelKey: 'personalization.localeZhCN',
      descKey: 'personalization.localeChineseDesc'
    },
    {
      id: 'en-US',
      labelKey: 'personalization.localeEnglish',
      descKey: 'personalization.localeEnglishDesc'
    }
  ];

  const localeLabel = computed(() => {
    void currentLocale.value;
    const found = localeOptions.find((option) => option.id === locale.value);
    return found ? t(found.labelKey) : t('personalization.localeZhCN');
  });

  const selectLocaleOption = (nextLocale: LocaleKey) => {
    setLocale(nextLocale);
    // 同步到后端个人偏好（personalization.json ui_locale）：后端用户可见消息语言随动
    personalization.updateField({ key: 'ui_locale', value: nextLocale });
  };

  const applyThemeOption = async (theme: ThemeKey) => {
    activeTheme.value = theme;
    setTheme(theme);

    // 同步更新到store并立即保存到后端配置文件（统一保存队列）
    personalization.updateField({ key: 'theme', value: theme });
    await personalization.flushAutoSave();
  };

  const context = {
    activeTheme,
    blockDisplayLabel,
    blockDisplayOptions,
    commitProjectMemoryInjectLimitInput,
    commitRecentConversationsPromptLimitInput,
    compactMessageDisplayLabel,
    compactMessageDisplayOptions,
    currentBlockDisplayMode,
    currentCompactMessageDisplay,
    defaultModelLabel,
    filteredModelOptions,
    form,
    goalTokenLimitEnabled,
    handleCompressionNumberInput,
    handleMinimalExpandHeightLimitedChange,
    handleProjectMemoryInjectLimitInput,
    handleRecentConversationsPromptLimitInput,
    handleStackedHideBordersChange,
    imageCompressionLabel,
    imageCompressionOptions,
    isAdmin,
    isEffortActive,
    isRunModeActive,
    loading,
    locale,
    localeLabel,
    localeOptions,
    minimalExpandHeightLimited,
    permissionModeLabel,
    personalization,
    projectMemoryInjectLimitMin,
    reasoningEffortLabel,
    recentConversationsPromptLimitRange,
    restoreCompressionDefaults,
    restoreProjectMemoryInjectLimit,
    restoreRecentConversationsPromptLimit,
    reviewAgentDefs,
    reviewAgentOf,
    runModeLabel,
    saveSubAgentSettings,
    saving,
    selectBlockDisplayMode,
    selectCompactMessageDisplay,
    selectDefaultModel,
    selectDefaultPermissionMode,
    selectDefaultReasoningEffort,
    selectDefaultRunMode,
    selectDefaultWorkMode,
    selectImageCompression,
    selectLocaleOption,
    selectThemeOption,
    selectVersioningBackupMode,
    skillsCatalog,
    stackedHideBorders,
    subAgentMaxInstances,
    subAgentCompressThreshold,
    subAgentModels,
    subAgentSettingsSaving,
    subAgentSettingsLoading,
    subAgentSettingsLoaded,
    subAgentSettingsError,
    themeLabel,
    themeOptions,
    toggleCategory,
    toggleGoalTokenLimit,
    toggleUpdating,
    toolCategories,
    toolLoadingRegistry,
    updateReviewAgent,
    updateReviewAgentInt,
    versioningBackupModeLabel,
    workModeLabel,
    runModeOptions,
    reasoningEffortOptions,
    permissionModeOptions,
    permissionDescKey,
    wsDescKey,
    workModeOptions,
    clampGoalMaxTurns,
    clampGoalMaxTokens
  };
  provide(PERSONALIZATION_CONTEXT_KEY, context);
}
