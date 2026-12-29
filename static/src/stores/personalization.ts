import { defineStore } from 'pinia';
import { browserLocation } from '@/utils/browserLocation';
import { t, currentLocale, setLocale } from '@/locales';
import { useModelStore } from './model';
import type { PinnedConversation } from '@/components/sidebar/pinnedConversation';
import { applyThemeKey } from '@/utils/theme';
import {
  confirmConversationFontFamilySaved,
  confirmConversationFontSizeSaved,
  conversationFontFamily,
  conversationFontSize,
  hasPendingConversationFontFamily,
  hasPendingConversationFontSize,
  hydrateConversationFontFamily,
  hydrateConversationFontSize,
  normalizeConversationFontSize,
  readConversationFontFamilyCache,
  readConversationFontSizeCache,
  selectConversationFontFamily,
  selectConversationFontSize,
  type ConversationFontFamily
} from '@/utils/conversationFontSize';
import { createSaveQueue } from '@/utils/saveQueue';
import type { SaveQueue, SaveRunContext } from '@/utils/saveQueue';
import { DEFAULT_SEND_SHORTCUT, normalizeSendShortcut } from '@/utils/sendShortcut';
import type { SendShortcut } from '@/utils/sendShortcut';

// 语气预设：模块顶层禁止调 t()，这里只存 key，由 getter tonePresets 在读取时 t(key) 求值（随语言切换刷新）
const TONE_PRESET_KEYS = [
  'stores.toneChatty',
  'stores.toneHumorous',
  'stores.toneBlunt',
  'stores.toneEncouraging',
  'stores.tonePoetic',
  'stores.toneCorporate',
  'stores.toneUnconventional',
  'stores.toneEmpathetic'
] as const;

export type BlockDisplayMode = 'traditional' | 'stacked' | 'minimal';
export type CompactMessageDisplay = 'full' | 'brief' | 'hidden' | 'hide_all';
type RunMode = 'fast' | 'thinking';
export type ReasoningEffort = 'low' | 'medium' | 'high' | 'xhigh' | 'max';
type PermissionMode = 'readonly' | 'approval' | 'auto_approval' | 'unrestricted';
export type WorkMode = 'plan' | 'ask' | 'execute';
type CommunicationStyle = 'default' | 'human_like' | 'auto';
type ConversationContinuity = 'low' | 'medium' | 'high';

/** 与后端 DEFAULT_PERSONALIZATION_CONFIG['review_agents'] 保持一致 */
const defaultReviewAgents = (): Record<ReviewAgentKey, ReviewAgentSetting> => ({
  auto_approval: {
    model: '',
    max_rounds: 10
  },
  goal_review: {
    model: '',
    max_rounds: 10
  },
  workflow_review: {
    model: '',
    max_rounds: 10
  }
});

/** 清洗后端返回的 review_agents：缺键/类型错时回落默认值，数值钳到合理区间 */
const sanitizeReviewAgents = (raw: any): Record<ReviewAgentKey, ReviewAgentSetting> => {
  const defaults = defaultReviewAgents();
  const src = raw && typeof raw === 'object' ? raw : {};
  const clamp = (v: any, fallback: number, lo: number, hi: number): number => {
    const n = typeof v === 'number' ? v : parseInt(v, 10);
    if (!Number.isFinite(n)) return fallback;
    return Math.max(lo, Math.min(Math.trunc(n), hi));
  };
  const keys: ReviewAgentKey[] = ['auto_approval', 'goal_review', 'workflow_review'];
  const out = {} as Record<ReviewAgentKey, ReviewAgentSetting>;
  for (const key of keys) {
    const d = defaults[key];
    const item = src[key] && typeof src[key] === 'object' ? src[key] : {};
    out[key] = {
      model: typeof item.model === 'string' ? item.model : '',
      max_rounds: clamp(item.max_rounds, d.max_rounds, 1, 50)
    };
  }
  return out;
};

/** 审核智能体键：自动审批 / 目标审核 / 工作流审核 */
export type ReviewAgentKey = 'auto_approval' | 'goal_review' | 'workflow_review';
/** 思考模式固定开启、推理强度走模型默认，均不提供设置项（后端 review_model_caller） */
export interface ReviewAgentSetting {
  /** 注册表模型 key（与主模型选择器同源，含 openai-codex/ 前缀）；留空 = 自动规则 */
  model: string;
  /** 审核最大轮次 */
  max_rounds: number;
}

interface PersonalForm {
  enabled: boolean;
  communication_style: CommunicationStyle;
  conversation_continuity: ConversationContinuity;
  morality_level: 'low' | 'medium' | 'high';
  adult_content_restriction: 'none' | 'low' | 'medium' | 'high';
  auto_generate_title: boolean;
  /** 标题生成模型（注册表模型 key）；留空 = 自动规则 */
  title_model: string;
  thinking_summary_enabled: boolean;
  thinking_summary_model: string;
  thinking_summary_interval_seconds: number;
  /** 传统子智能体分档模型；空值表示未配置。 */
  sub_agent_model_high: string;
  sub_agent_model_medium: string;
  sub_agent_model_low: string;
  recent_conversations_prompt_enabled: boolean;
  recent_conversations_prompt_limit: number | string;
  project_memory_inject_limit: number | string | null;
  tool_intent_enabled: boolean;
  tool_loading_enabled: boolean;
  /** 默认延迟加载的工具名列表（仅影响新建对话） */
  tool_loading_deferred: string[];
  /** 网页提取白名单直提开关（默认开启） */
  webpage_direct_extract_enabled: boolean;
  /** 用户追加的直提白名单域名（内置 github.com 不在此列） */
  webpage_direct_extract_domains: string[];
  /** Tavily API 密钥（设置页「网络搜索」配置；为空时后端回退环境变量） */
  tavily_api_key: string;
  /** 搜索服务商选择（tavily/bocha/exa/parallel/searxng） */
  search_provider: string;
  /** 博查 API 密钥 */
  bocha_api_key: string;
  /** Exa API 密钥 */
  exa_api_key: string;
  /** Parallel API 密钥 */
  parallel_api_key: string;
  /** SearXNG 实例地址（自托管，无需密钥） */
  searxng_base_url: string;
  /** 网页提取商选择（jina/tavily/exa/parallel；白名单直提为唯一自动回退层） */
  webpage_extract_provider: string;
  /** Jina Reader API 密钥（可选；为空=匿名限速调用） */
  jina_api_key: string;
  require_read_before_edit: boolean;
  omit_disabled_tools: boolean;
  enhanced_tool_display: boolean;
  compact_message_display: CompactMessageDisplay;
  block_display_mode: BlockDisplayMode;
  conversation_font_size: number;
  conversation_font_family: ConversationFontFamily;
  show_status_avatar: boolean;
  show_git_status_bar: boolean;
  send_shortcut: SendShortcut;
  guidance_delivery: 'after_step' | 'immediate';
  git_worktree_enabled: boolean;
  auto_open_terminal_panel: boolean;
  quick_dock_auto_expand: boolean;
  preview_auto_open: boolean;
  browser_tools_default: boolean;
  browser_auto_open: boolean;
  browser_download_dir: string;
  file_preview_auto_wrap: boolean;
  edit_summary_live_display: boolean;
  modify_history_enabled: boolean;
  stacked_hide_borders: boolean;
  minimal_expand_height_limited: boolean;
  enhanced_tool_display_categories: string[];
  enabled_skills: string[];
  reply_language: string;
  self_identify: string;
  user_name: string;
  use_custom_names: boolean;
  profession: string;
  tone: string;
  considerations: string;
  disabled_tool_categories: string[];
  enabled_tool_categories: string[];
  default_run_mode: RunMode | null;
  default_reasoning_effort: ReasoningEffort | null;
  default_permission_mode: PermissionMode;
  default_work_mode: WorkMode;
  versioning_enabled_by_default: boolean;
  versioning_restore_mode: 'overwrite';
  default_model: string | null;
  /** 用户级模型可见性：模型选择器中隐藏的注册表模型 key 列表（每用户独立） */
  hidden_models: string[];
  image_compression: string;
  auto_shallow_compress_enabled: boolean;
  auto_deep_compress_enabled: boolean;
  adaptive_compress_enabled: boolean;
  shallow_compress_trigger_tokens: number | null;
  shallow_compress_keep_recent_tools: number | null;
  shallow_compress_keep_user_turn_tools: number | null;
  shallow_compress_max_replace_per_round: number | null;
  shallow_compress_trigger_tool_calls_interval: number | null;
  deep_compress_trigger_tokens: number | null;
  agents_md_auto_inject: boolean;
  claude_md_auto_inject: boolean;
  agents_skills_scan_enabled: boolean;
  group_sidebar_by_workspace: boolean;
  sidebar_pinned_workspaces: string[];
  sidebar_pinned_conversations: PinnedConversation[];
  sidebar_workspace_order: string[];
  theme: 'classic' | 'light' | 'dark';
  ui_locale: 'zh-CN' | 'en-US';
  display_currency: 'USD' | 'CNY';
  /** 输入栏 Token 圆环与用量抽屉是否显示订阅额度 */
  subscription_quota_enabled: boolean;
  /** auto-跟随当前模型 / opencode-OpenCode Go / chatgpt-ChatGPT */
  subscription_quota_source: 'auto' | 'opencode' | 'chatgpt';
  goal_review_mode: 'readonly' | 'active';
  goal_end_conditions: string[];
  goal_max_turns: number;
  goal_max_tokens: number | null;
  full_access_warning_dismissed: boolean;
  allow_auto_approve_full_access: boolean;
  review_agents: Record<ReviewAgentKey, ReviewAgentSetting>;
}

interface ExperimentState {
  blockDisplayMode: BlockDisplayMode;
  compactMessageDisplay: CompactMessageDisplay;
}

interface PersonalizationState {
  loading: boolean;
  saving: boolean;
  loaded: boolean;
  status: string;
  error: string;
  toggleUpdating: boolean;
  form: PersonalForm;
  toolCategories: Array<{
    id: string;
    label: string;
    defaultEnabled: boolean;
    lockedState: boolean | null;
  }>;
  toolLoadingRegistry: Array<{ key: string; tools: string[] }>;
  skillsCatalog: Array<{ id: string; label: string; description?: string }>;
  recentConversationsPromptLimitRange: { min: number; max: number };
  projectMemoryInjectLimitMin: number;
  experiments: ExperimentState;
}

const DEFAULT_RECENT_CONVERSATIONS_PROMPT_LIMIT = 10;
const DEFAULT_RECENT_CONVERSATIONS_PROMPT_LIMIT_RANGE = { min: 1, max: 30 };
const DEFAULT_PROJECT_MEMORY_INJECT_LIMIT = 20;
const PROJECT_MEMORY_INJECT_LIMIT_MIN = 5;
const RUN_MODE_OPTIONS: RunMode[] = ['fast', 'thinking'];
const REASONING_EFFORT_OPTIONS: ReasoningEffort[] = ['low', 'medium', 'high', 'xhigh', 'max'];
const EXPERIMENT_STORAGE_KEY = 'agents_personalization_experiments';
const THEME_STORAGE_KEY = 'agents_ui_theme';
const STACKED_HIDE_BORDERS_STORAGE_KEY = 'agents_stacked_hide_borders';
const MINIMAL_EXPAND_HEIGHT_LIMITED_STORAGE_KEY = 'agents_minimal_expand_height_limited';
const QUICK_DOCK_AUTO_EXPAND_STORAGE_KEY = 'agents_quick_dock_auto_expand';

const loadCachedTheme = (): PersonalForm['theme'] => {
  if (typeof window === 'undefined' || !window.localStorage) {
    return 'classic';
  }
  const saved = window.localStorage.getItem(THEME_STORAGE_KEY);
  return saved === 'light' || saved === 'dark' || saved === 'classic' ? saved : 'classic';
};

const loadCachedStackedHideBorders = (): boolean => {
  if (typeof window === 'undefined' || !window.localStorage) {
    return false;
  }
  return window.localStorage.getItem(STACKED_HIDE_BORDERS_STORAGE_KEY) === 'true';
};

const loadCachedBlockDisplayMode = (): BlockDisplayMode => {
  if (typeof window === 'undefined' || !window.localStorage) {
    return 'minimal';
  }
  try {
    const raw = window.localStorage.getItem(EXPERIMENT_STORAGE_KEY);
    if (!raw) {
      return 'minimal';
    }
    const parsed = JSON.parse(raw);
    if (
      typeof parsed?.blockDisplayMode === 'string' &&
      ['traditional', 'stacked', 'minimal'].includes(parsed.blockDisplayMode)
    ) {
      return parsed.blockDisplayMode as BlockDisplayMode;
    }
  } catch (error) {
    console.warn('读取堆叠块显示模式缓存失败：', error);
  }
  return 'minimal';
};

const persistStackedHideBorders = (value: boolean) => {
  if (typeof window === 'undefined' || !window.localStorage) {
    return;
  }
  try {
    window.localStorage.setItem(STACKED_HIDE_BORDERS_STORAGE_KEY, value ? 'true' : 'false');
  } catch (error) {
    console.warn('写入堆叠块边线设置失败：', error);
  }
};

/**
 * 快捷窗口自动展开设置的本地缓存（与主题缓存同理）：
 * 进入页面时个性化接口是异步的，首帧渲染必须同步拿到该设置，
 * 否则 QuickDock 只能先按默认值渲染再等接口纠偏，产生「先展开再收起」/「先空再展开」闪烁。
 */
export const loadCachedQuickDockAutoExpand = (): boolean => {
  if (typeof window === 'undefined' || !window.localStorage) {
    return true;
  }
  const saved = window.localStorage.getItem(QUICK_DOCK_AUTO_EXPAND_STORAGE_KEY);
  return saved === null ? true : saved === 'true';
};

/** 是否已有自动展开设置的本地缓存（无缓存的首次访问仍需等接口就绪） */
export const hasCachedQuickDockAutoExpand = (): boolean => {
  if (typeof window === 'undefined' || !window.localStorage) {
    return false;
  }
  return window.localStorage.getItem(QUICK_DOCK_AUTO_EXPAND_STORAGE_KEY) !== null;
};

const persistQuickDockAutoExpand = (value: boolean) => {
  if (typeof window === 'undefined' || !window.localStorage) {
    return;
  }
  try {
    window.localStorage.setItem(QUICK_DOCK_AUTO_EXPAND_STORAGE_KEY, value ? 'true' : 'false');
  } catch (error) {
    console.warn('写入快捷窗口自动展开设置缓存失败：', error);
  }
};

const loadCachedMinimalExpandHeightLimited = (): boolean => {
  if (typeof window === 'undefined' || !window.localStorage) {
    return true;
  }
  const saved = window.localStorage.getItem(MINIMAL_EXPAND_HEIGHT_LIMITED_STORAGE_KEY);
  return saved === null ? true : saved === 'true';
};

const persistMinimalExpandHeightLimited = (value: boolean) => {
  if (typeof window === 'undefined' || !window.localStorage) {
    return;
  }
  try {
    window.localStorage.setItem(
      MINIMAL_EXPAND_HEIGHT_LIMITED_STORAGE_KEY,
      value ? 'true' : 'false'
    );
  } catch (error) {
    console.warn('写入极简展开高度限制设置失败：', error);
  }
};

const defaultForm = (): PersonalForm => ({
  enabled: false,
  communication_style: 'default',
  conversation_continuity: 'medium',
  morality_level: 'medium',
  adult_content_restriction: 'medium',
  auto_generate_title: true,
  title_model: '',
  thinking_summary_enabled: false,
  thinking_summary_model: '',
  thinking_summary_interval_seconds: 20,
  sub_agent_model_high: '',
  sub_agent_model_medium: '',
  sub_agent_model_low: '',
  recent_conversations_prompt_enabled: false,
  recent_conversations_prompt_limit: DEFAULT_RECENT_CONVERSATIONS_PROMPT_LIMIT,
  project_memory_inject_limit: DEFAULT_PROJECT_MEMORY_INJECT_LIMIT,
  tool_intent_enabled: true,
  tool_loading_enabled: false,
  tool_loading_deferred: [],
  webpage_direct_extract_enabled: true,
  webpage_direct_extract_domains: [],
  tavily_api_key: '',
  search_provider: 'tavily',
  bocha_api_key: '',
  exa_api_key: '',
  parallel_api_key: '',
  searxng_base_url: '',
  webpage_extract_provider: 'jina',
  jina_api_key: '',
  require_read_before_edit: false,
  omit_disabled_tools: false,
  enhanced_tool_display: true,
  compact_message_display: 'hide_all',
  block_display_mode: loadCachedBlockDisplayMode(),
  conversation_font_size: conversationFontSize.value,
  conversation_font_family: conversationFontFamily.value,
  show_status_avatar: true,
  show_git_status_bar: true,
  send_shortcut: DEFAULT_SEND_SHORTCUT,
  guidance_delivery: 'after_step',
  git_worktree_enabled: false,
  auto_open_terminal_panel: true,
  quick_dock_auto_expand: loadCachedQuickDockAutoExpand(),
  preview_auto_open: false,
  browser_tools_default: false,
  browser_auto_open: true,
  browser_download_dir: '',
  file_preview_auto_wrap: false,
  edit_summary_live_display: false,
  modify_history_enabled: true,
  stacked_hide_borders: loadCachedStackedHideBorders(),
  minimal_expand_height_limited: loadCachedMinimalExpandHeightLimited(),
  enhanced_tool_display_categories: [],
  enabled_skills: [],
  reply_language: 'auto',
  self_identify: '',
  user_name: '',
  use_custom_names: false,
  profession: '',
  tone: '',
  considerations: '',
  disabled_tool_categories: [],
  enabled_tool_categories: [],
  default_run_mode: null,
  default_reasoning_effort: null,
  default_permission_mode: 'approval',
  default_work_mode: 'plan',
  versioning_enabled_by_default: true,
  versioning_restore_mode: 'overwrite',
  default_model: null,
  hidden_models: [],
  image_compression: 'original',
  auto_shallow_compress_enabled: false,
  auto_deep_compress_enabled: true,
  adaptive_compress_enabled: false,
  shallow_compress_trigger_tokens: null,
  shallow_compress_keep_recent_tools: null,
  shallow_compress_keep_user_turn_tools: null,
  shallow_compress_max_replace_per_round: null,
  shallow_compress_trigger_tool_calls_interval: null,
  deep_compress_trigger_tokens: null,
  agents_md_auto_inject: false,
  claude_md_auto_inject: false,
  agents_skills_scan_enabled: true,
  group_sidebar_by_workspace: false,
  sidebar_pinned_workspaces: [],
  sidebar_pinned_conversations: [],
  sidebar_workspace_order: [],
  theme: loadCachedTheme(),
  ui_locale: 'zh-CN' as 'zh-CN' | 'en-US',
  display_currency: 'USD' as 'USD' | 'CNY',
  subscription_quota_enabled: true,
  subscription_quota_source: 'auto' as 'auto' | 'opencode' | 'chatgpt',
  goal_review_mode: 'readonly',
  goal_end_conditions: ['max_turns'],
  goal_max_turns: 5,
  goal_max_tokens: null,
  full_access_warning_dismissed: false,
  allow_auto_approve_full_access: false,
  review_agents: defaultReviewAgents()
});

const defaultExperimentState = (): ExperimentState => ({
  blockDisplayMode: 'minimal',
  compactMessageDisplay: 'hide_all'
});

const loadExperimentState = (): ExperimentState => {
  if (typeof window === 'undefined' || !window.localStorage) {
    return defaultExperimentState();
  }
  try {
    const raw = window.localStorage.getItem(EXPERIMENT_STORAGE_KEY);
    if (!raw) {
      return defaultExperimentState();
    }
    const parsed = JSON.parse(raw);

    // 兼容旧版 stackedBlocksEnabled
    let blockDisplayMode: BlockDisplayMode = defaultExperimentState().blockDisplayMode;
    if (
      typeof parsed?.blockDisplayMode === 'string' &&
      ['traditional', 'stacked', 'minimal'].includes(parsed.blockDisplayMode)
    ) {
      blockDisplayMode = parsed.blockDisplayMode;
    } else if (typeof parsed?.stackedBlocksEnabled === 'boolean') {
      // 兼容旧版：true -> stacked, false -> traditional
      blockDisplayMode = parsed.stackedBlocksEnabled ? 'stacked' : 'traditional';
    }

    let compactMessageDisplay: CompactMessageDisplay =
      defaultExperimentState().compactMessageDisplay;
    if (
      typeof parsed?.compactMessageDisplay === 'string' &&
      ['full', 'brief', 'hidden', 'hide_all'].includes(parsed.compactMessageDisplay)
    ) {
      compactMessageDisplay = parsed.compactMessageDisplay;
    }

    return {
      blockDisplayMode,
      compactMessageDisplay
    };
  } catch (error) {
    console.warn('无法读取实验功能设置：', error);
    return defaultExperimentState();
  }
};

/** 一次自动保存的结果（toggleEnabled 等需要即时反馈的入口据此提示/回滚） */
interface AutoSaveOutcome {
  ok: boolean;
  result?: any;
  error?: string;
}

// keepalive 请求体浏览器上限 64KB，留余量；超限时退化为普通请求
const KEEPALIVE_BODY_LIMIT = 60 * 1024;

// 自动保存合并队列（非响应式，避免触发不必要的重渲染）：停手 1s 保存、连续修改最长 3s 一次、
// 同时最多一个请求在途。每个窗口只提交实际改动的字段，避免用旧表单覆盖其他窗口已保存的值。
let autoSaveQueue: SaveQueue<AutoSaveOutcome> | null = null;
let autoSaveLifecycleBound = false;
const pendingAutoSave = new Map<keyof PersonalForm, PersonalForm[keyof PersonalForm]>();

/** 离开页面／切到后台立即保存；输入框失焦时保存积压修改 */
const bindAutoSaveLifecycle = (queue: SaveQueue<AutoSaveOutcome>) => {
  if (autoSaveLifecycleBound || typeof window === 'undefined') {
    return;
  }
  autoSaveLifecycleBound = true;
  const flushForUnload = () => {
    if (queue.hasPending()) {
      void queue.flush({ keepalive: true });
    }
  };
  window.addEventListener('pagehide', flushForUnload);
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'hidden') {
      flushForUnload();
    }
  });
  document.addEventListener(
    'focusout',
    () => {
      if (queue.hasPending()) {
        void queue.flush();
      }
    },
    true
  );
};

export const usePersonalizationStore = defineStore('personalization', {
  state: (): PersonalizationState => ({
    loading: false,
    saving: false,
    loaded: false,
    status: '',
    error: '',
    toggleUpdating: false,
    form: defaultForm(),
    toolCategories: [],
    toolLoadingRegistry: [],
    skillsCatalog: [],
    recentConversationsPromptLimitRange: { ...DEFAULT_RECENT_CONVERSATIONS_PROMPT_LIMIT_RANGE },
    projectMemoryInjectLimitMin: PROJECT_MEMORY_INJECT_LIMIT_MIN,
    experiments: loadExperimentState()
  }),
  getters: {
    // 语气预设：响应式依赖 currentLocale，语言切换时自动刷新
    tonePresets: () => {
      void currentLocale.value;
      return TONE_PRESET_KEYS.map((key) => t(key));
    }
  },
  actions: {
    async fetchPersonalization() {
      const fontSizeCache = readConversationFontSizeCache();
      const fontFamilyCache = readConversationFontFamilyCache();
      this.loading = true;
      if (!this.loaded) this.error = '';
      try {
        const resp = await fetch('/api/personalization');
        const result = await resp.json();
        if (!resp.ok || !result.success) {
          throw new Error(result.error || t('common.loadFailed'));
        }
        this.applyPersonalizationData(result.data || {}, fontSizeCache, fontFamilyCache);
        if (/^\/settings(?:\/|$)/.test(browserLocation.pathname)) {
          if (hasPendingConversationFontSize()) this.scheduleAutoSave('conversation_font_size');
          if (hasPendingConversationFontFamily()) this.scheduleAutoSave('conversation_font_family');
        }
        this.applyPersonalizationMeta(result);
        if (!pendingAutoSave.size && !this.saving) this.error = '';
        this.loaded = true;
      } catch (error: any) {
        this.error = error?.message || t('common.loadFailed');
      } finally {
        this.loading = false;
      }
    },
    applyPersonalizationData(
      data: any,
      fontSizeCache = readConversationFontSizeCache(),
      fontFamilyCache = readConversationFontFamilyCache()
    ) {
      hydrateConversationFontSize(data.conversation_font_size, fontSizeCache);
      hydrateConversationFontFamily(data.conversation_font_family, fontFamilyCache);
      // 若后端未返回默认模型（旧版本接口），保持当前已选模型而不是回退到内置模型
      const fallbackModel =
        this.form && typeof this.form.default_model === 'string' ? this.form.default_model : null;
      const fallbackTheme = this.form?.theme || loadCachedTheme();
      this.form = {
        enabled: !!data.enabled,
        communication_style:
          data.communication_style === 'human_like' || data.communication_style === 'auto'
            ? data.communication_style
            : 'default',
        conversation_continuity:
          data.conversation_continuity === 'low' || data.conversation_continuity === 'high'
            ? data.conversation_continuity
            : 'medium',
        morality_level:
          data.morality_level === 'low' || data.morality_level === 'high'
            ? data.morality_level
            : 'medium',
        adult_content_restriction:
          data.adult_content_restriction === 'none' ||
          data.adult_content_restriction === 'low' ||
          data.adult_content_restriction === 'high'
            ? data.adult_content_restriction
            : 'medium',
        auto_generate_title: data.auto_generate_title !== false,
        title_model: typeof data.title_model === 'string' ? data.title_model : '',
        thinking_summary_enabled: !!data.thinking_summary_enabled && !!data.thinking_summary_model,
        thinking_summary_model:
          typeof data.thinking_summary_model === 'string' ? data.thinking_summary_model : '',
        thinking_summary_interval_seconds:
          typeof data.thinking_summary_interval_seconds === 'number' &&
          Number.isFinite(data.thinking_summary_interval_seconds)
            ? Math.min(3600, Math.max(1, Math.trunc(data.thinking_summary_interval_seconds)))
            : 20,
        sub_agent_model_high:
          typeof data.sub_agent_model_high === 'string' ? data.sub_agent_model_high : '',
        sub_agent_model_medium:
          typeof data.sub_agent_model_medium === 'string' ? data.sub_agent_model_medium : '',
        sub_agent_model_low:
          typeof data.sub_agent_model_low === 'string' ? data.sub_agent_model_low : '',
        recent_conversations_prompt_enabled: !!data.recent_conversations_prompt_enabled,
        recent_conversations_prompt_limit: this.normalizeRecentConversationsPromptLimit(
          data.recent_conversations_prompt_limit
        ),
        project_memory_inject_limit: this.normalizeProjectMemoryInjectLimit(
          data.project_memory_inject_limit
        ),
        tool_intent_enabled: !!data.tool_intent_enabled,
        tool_loading_enabled: data.tool_loading_enabled === true,
        tool_loading_deferred: Array.isArray(data.tool_loading_deferred)
          ? data.tool_loading_deferred.filter((item: any) => typeof item === 'string')
          : [],
        webpage_direct_extract_enabled: data.webpage_direct_extract_enabled !== false,
        webpage_direct_extract_domains: Array.isArray(data.webpage_direct_extract_domains)
          ? data.webpage_direct_extract_domains.filter(
              (item: any) => typeof item === 'string' && item.trim()
            )
          : [],
        tavily_api_key: typeof data.tavily_api_key === 'string' ? data.tavily_api_key.trim() : '',
        search_provider: ['tavily', 'bocha', 'exa', 'parallel', 'searxng'].includes(
          String(data.search_provider || '')
        )
          ? String(data.search_provider)
          : 'tavily',
        bocha_api_key: typeof data.bocha_api_key === 'string' ? data.bocha_api_key.trim() : '',
        exa_api_key: typeof data.exa_api_key === 'string' ? data.exa_api_key.trim() : '',
        parallel_api_key:
          typeof data.parallel_api_key === 'string' ? data.parallel_api_key.trim() : '',
        searxng_base_url:
          typeof data.searxng_base_url === 'string' ? data.searxng_base_url.trim() : '',
        webpage_extract_provider: ['jina', 'tavily', 'exa', 'parallel'].includes(
          String(data.webpage_extract_provider || '')
        )
          ? String(data.webpage_extract_provider)
          : 'jina',
        jina_api_key: typeof data.jina_api_key === 'string' ? data.jina_api_key.trim() : '',
        require_read_before_edit: data.require_read_before_edit === true,
        omit_disabled_tools: data.omit_disabled_tools === true,
        enhanced_tool_display: data.enhanced_tool_display !== false,
        compact_message_display:
          data.compact_message_display === 'full' ||
          data.compact_message_display === 'brief' ||
          data.compact_message_display === 'hidden'
            ? data.compact_message_display
            : 'hide_all',
        block_display_mode:
          data.block_display_mode === 'traditional' ||
          data.block_display_mode === 'stacked' ||
          data.block_display_mode === 'minimal'
            ? data.block_display_mode
            : 'minimal',
        conversation_font_size: conversationFontSize.value,
        conversation_font_family: conversationFontFamily.value,
        show_status_avatar: data.show_status_avatar !== false,
        show_git_status_bar: data.show_git_status_bar !== false,
        send_shortcut: normalizeSendShortcut(data.send_shortcut),
        guidance_delivery: data.guidance_delivery === 'immediate' ? 'immediate' : 'after_step',
        git_worktree_enabled: data.git_worktree_enabled === true,
        auto_open_terminal_panel: data.auto_open_terminal_panel !== false,
        quick_dock_auto_expand: data.quick_dock_auto_expand !== false,
        preview_auto_open: !!data.preview_auto_open,
        browser_tools_default: data.browser_tools_default === true,
        browser_auto_open: data.browser_auto_open !== false,
        browser_download_dir:
          typeof data.browser_download_dir === 'string' ? data.browser_download_dir : '',
        file_preview_auto_wrap: !!data.file_preview_auto_wrap,
        edit_summary_live_display: !!data.edit_summary_live_display,
        modify_history_enabled: data.modify_history_enabled !== false,
        stacked_hide_borders: !!data.stacked_hide_borders,
        minimal_expand_height_limited: data.minimal_expand_height_limited !== false,
        enhanced_tool_display_categories: Array.isArray(data.enhanced_tool_display_categories)
          ? data.enhanced_tool_display_categories.filter(
              (item: unknown) => typeof item === 'string'
            )
          : [],
        enabled_skills: Array.isArray(data.enabled_skills)
          ? data.enabled_skills.filter((item: unknown) => typeof item === 'string')
          : [],
        reply_language: data.reply_language || 'auto',
        self_identify: data.self_identify || '',
        user_name: data.user_name || '',
        use_custom_names: !!data.use_custom_names,
        profession: data.profession || '',
        tone: data.tone || '',
        considerations:
          typeof data.considerations === 'string'
            ? data.considerations
            : Array.isArray(data.considerations)
              ? data.considerations.filter((item: unknown) => typeof item === 'string').join('\n')
              : '',
        enabled_tool_categories: Array.isArray(data.enabled_tool_categories)
          ? data.enabled_tool_categories.filter((item: unknown) => typeof item === 'string')
          : [],
        disabled_tool_categories: Array.isArray(data.disabled_tool_categories)
          ? data.disabled_tool_categories.filter((item: unknown) => typeof item === 'string')
          : [],
        default_run_mode: (() => {
          // 历史值 deep 映射为 thinking
          const saved = data.default_run_mode === 'deep' ? 'thinking' : data.default_run_mode;
          return typeof saved === 'string' && RUN_MODE_OPTIONS.includes(saved as RunMode)
            ? (saved as RunMode)
            : null;
        })(),
        default_reasoning_effort:
          typeof data.default_reasoning_effort === 'string' &&
          REASONING_EFFORT_OPTIONS.includes(data.default_reasoning_effort as ReasoningEffort)
            ? (data.default_reasoning_effort as ReasoningEffort)
            : null,
        default_permission_mode:
          data.default_permission_mode === 'readonly' ||
          data.default_permission_mode === 'approval' ||
          data.default_permission_mode === 'auto_approval' ||
          data.default_permission_mode === 'unrestricted'
            ? data.default_permission_mode
            : 'approval',
        default_work_mode:
          data.default_work_mode === 'plan' ||
          data.default_work_mode === 'ask' ||
          data.default_work_mode === 'execute'
            ? data.default_work_mode
            : 'plan',
        versioning_enabled_by_default: data.versioning_enabled_by_default !== false,
        versioning_restore_mode: 'overwrite',
        default_model: typeof data.default_model === 'string' ? data.default_model : fallbackModel,
        hidden_models: Array.isArray(data.hidden_models)
          ? data.hidden_models.filter((item: unknown) => typeof item === 'string' && item.trim())
          : [],
        image_compression:
          typeof data.image_compression === 'string' ? data.image_compression : 'original',
        auto_shallow_compress_enabled: !!data.auto_shallow_compress_enabled,
        auto_deep_compress_enabled: !!data.auto_deep_compress_enabled,
        adaptive_compress_enabled: !!data.adaptive_compress_enabled,
        shallow_compress_trigger_tokens: this.normalizeCompressionNumber(
          data.shallow_compress_trigger_tokens
        ),
        shallow_compress_keep_recent_tools: this.normalizeCompressionNumber(
          data.shallow_compress_keep_recent_tools
        ),
        shallow_compress_keep_user_turn_tools: this.normalizeCompressionNumber(
          data.shallow_compress_keep_user_turn_tools
        ),
        shallow_compress_max_replace_per_round: this.normalizeCompressionNumber(
          data.shallow_compress_max_replace_per_round
        ),
        shallow_compress_trigger_tool_calls_interval: this.normalizeCompressionNumber(
          data.shallow_compress_trigger_tool_calls_interval
        ),
        deep_compress_trigger_tokens: this.normalizeCompressionNumber(
          data.deep_compress_trigger_tokens
        ),
        agents_md_auto_inject: !!data.agents_md_auto_inject,
        claude_md_auto_inject: !!data.claude_md_auto_inject,
        agents_skills_scan_enabled:
          data.agents_skills_scan_enabled === undefined ? true : !!data.agents_skills_scan_enabled,
        group_sidebar_by_workspace: !!data.group_sidebar_by_workspace,
        sidebar_pinned_workspaces: Array.isArray(data.sidebar_pinned_workspaces)
          ? data.sidebar_pinned_workspaces.filter((item: unknown) => typeof item === 'string')
          : [],
        sidebar_pinned_conversations: Array.isArray(data.sidebar_pinned_conversations)
          ? data.sidebar_pinned_conversations
          : [],
        sidebar_workspace_order: Array.isArray(data.sidebar_workspace_order)
          ? data.sidebar_workspace_order.filter((item: unknown) => typeof item === 'string')
          : [],
        theme: ['classic', 'light', 'dark'].includes(data.theme) ? data.theme : fallbackTheme,
        ui_locale: ['zh-CN', 'en-US'].includes(data.ui_locale)
          ? data.ui_locale
          : this.form?.ui_locale || 'zh-CN',
        display_currency: data.display_currency === 'CNY' ? 'CNY' : 'USD',
        subscription_quota_enabled: data.subscription_quota_enabled !== false,
        subscription_quota_source: ['opencode', 'chatgpt'].includes(data.subscription_quota_source)
          ? data.subscription_quota_source
          : 'auto',
        goal_review_mode: data.goal_review_mode === 'active' ? 'active' : 'readonly',
        goal_end_conditions: Array.isArray(data.goal_end_conditions)
          ? data.goal_end_conditions.filter((x: any) => x === 'max_turns' || x === 'max_tokens')
          : ['max_turns'],
        goal_max_turns:
          typeof data.goal_max_turns === 'number' && data.goal_max_turns > 0
            ? data.goal_max_turns
            : 5,
        goal_max_tokens:
          typeof data.goal_max_tokens === 'number' && data.goal_max_tokens > 0
            ? data.goal_max_tokens
            : null,
        full_access_warning_dismissed: data.full_access_warning_dismissed === true,
        allow_auto_approve_full_access: data.allow_auto_approve_full_access === true,
        review_agents: sanitizeReviewAgents(data.review_agents)
      };
      // 如果theme发生变化，应用到界面
      const currentTheme =
        typeof window !== 'undefined' && window.localStorage
          ? window.localStorage.getItem(THEME_STORAGE_KEY)
          : null;
      if (this.form.theme !== currentTheme) {
        this.applyTheme(this.form.theme);
      }
      // 界面语言以后端个人偏好为准（多设备/多工作区共享），覆盖本地缓存
      if (this.form.ui_locale && this.form.ui_locale !== currentLocale.value) {
        setLocale(this.form.ui_locale);
      }
      persistStackedHideBorders(this.form.stacked_hide_borders);
      persistMinimalExpandHeightLimited(this.form.minimal_expand_height_limited);
      persistQuickDockAutoExpand(this.form.quick_dock_auto_expand);
      // 模型可见性镜像同步到 model store（选择器过滤单一数据源）
      useModelStore().setHiddenModels(this.form.hidden_models);
      // 简略消息显示：以配置文件为准，同步到旧版 localStorage 镜像供 ChatArea 读取。
      // 一次性迁移：后端仍为默认 full，但本地缓存遗留 brief（旧版纯前端记录）时，回写到配置文件。
      const cachedCompact = this.experiments.compactMessageDisplay;
      if (this.form.compact_message_display === 'full' && cachedCompact === 'brief') {
        this.form = { ...this.form, compact_message_display: 'brief' };
        this.scheduleAutoSave('compact_message_display');
      }
      // 一次性迁移：堆叠块显示模式旧版仅在 localStorage 保存，后端默认 minimal 时回写本地缓存值。
      const cachedBlockMode = this.experiments.blockDisplayMode;
      if (this.form.block_display_mode === 'minimal' && cachedBlockMode !== 'minimal') {
        this.form = { ...this.form, block_display_mode: cachedBlockMode };
      }
      this.experiments = {
        ...this.experiments,
        compactMessageDisplay: this.form.compact_message_display,
        blockDisplayMode: this.form.block_display_mode
      };
      this.persistExperiments();
      this.clearFeedback();
    },
    applyTheme(theme: 'classic' | 'light' | 'dark') {
      if (typeof window === 'undefined') return;
      // 同步到localStorage
      window.localStorage.setItem(THEME_STORAGE_KEY, theme);
      // DOM 应用与桌面跨视图同步统一由 utils/theme 负责
      applyThemeKey(theme);
    },
    normalizeCompressionNumber(value: any): number | null {
      if (value === null || typeof value === 'undefined' || value === '') {
        return null;
      }
      const parsed = Number(value);
      if (!Number.isFinite(parsed)) {
        return null;
      }
      const rounded = Math.round(parsed);
      if (rounded <= 0) {
        return null;
      }
      return rounded;
    },
    normalizeRecentConversationsPromptLimit(value: any): number {
      const parsed = Number(value);
      const min =
        this.recentConversationsPromptLimitRange.min ??
        DEFAULT_RECENT_CONVERSATIONS_PROMPT_LIMIT_RANGE.min;
      const max =
        this.recentConversationsPromptLimitRange.max ??
        DEFAULT_RECENT_CONVERSATIONS_PROMPT_LIMIT_RANGE.max;
      if (!Number.isFinite(parsed)) {
        return DEFAULT_RECENT_CONVERSATIONS_PROMPT_LIMIT;
      }
      return Math.max(min, Math.min(max, Math.round(parsed)));
    },
    normalizeProjectMemoryInjectLimit(value: any): number | null {
      // undefined（老接口未下发）/非法值 → 默认 20；null/''/0/负数 → null（无上限）；正整数钳到 >= min
      if (typeof value === 'undefined') {
        return DEFAULT_PROJECT_MEMORY_INJECT_LIMIT;
      }
      if (value === null || value === '') {
        return null;
      }
      const parsed = Number(value);
      if (!Number.isFinite(parsed)) {
        return DEFAULT_PROJECT_MEMORY_INJECT_LIMIT;
      }
      const rounded = Math.round(parsed);
      if (rounded <= 0) {
        return null;
      }
      const min = this.projectMemoryInjectLimitMin ?? PROJECT_MEMORY_INJECT_LIMIT_MIN;
      return Math.max(min, rounded);
    },
    applyPersonalizationMeta(payload: any) {
      if (payload && payload.recent_conversations_prompt_limit_range) {
        const { min, max } = payload.recent_conversations_prompt_limit_range;
        this.recentConversationsPromptLimitRange = {
          min: typeof min === 'number' ? min : DEFAULT_RECENT_CONVERSATIONS_PROMPT_LIMIT_RANGE.min,
          max: typeof max === 'number' ? max : DEFAULT_RECENT_CONVERSATIONS_PROMPT_LIMIT_RANGE.max
        };
      } else {
        this.recentConversationsPromptLimitRange = {
          ...DEFAULT_RECENT_CONVERSATIONS_PROMPT_LIMIT_RANGE
        };
      }
      if (payload && payload.project_memory_inject_limit_range) {
        const { min } = payload.project_memory_inject_limit_range;
        this.projectMemoryInjectLimitMin =
          typeof min === 'number' ? min : PROJECT_MEMORY_INJECT_LIMIT_MIN;
      } else {
        this.projectMemoryInjectLimitMin = PROJECT_MEMORY_INJECT_LIMIT_MIN;
      }
      if (payload && Array.isArray(payload.tool_categories)) {
        this.toolCategories = payload.tool_categories
          .map(
            (
              item: {
                id?: string;
                label?: string;
                default_enabled?: boolean;
                locked_state?: boolean;
              } = {}
            ) => ({
              defaultEnabled: item.default_enabled !== false,
              lockedState: typeof item.locked_state === 'boolean' ? item.locked_state : null,
              id: typeof item.id === 'string' ? item.id : String(item.id ?? ''),
              label:
                (item.label && String(item.label)) ||
                (typeof item.id === 'string' ? item.id : String(item.id ?? ''))
            })
          )
          .filter((item: { id: string }) => !!item.id);
      } else {
        this.toolCategories = [];
      }
      if (payload && Array.isArray(payload.tool_loading_registry)) {
        this.toolLoadingRegistry = payload.tool_loading_registry
          .map((item: { key?: string; tools?: any } = {}) => ({
            key: typeof item.key === 'string' ? item.key : String(item.key ?? ''),
            tools: Array.isArray(item.tools)
              ? item.tools.filter((n: any) => typeof n === 'string')
              : []
          }))
          .filter((item: { key: string }) => !!item.key);
      } else {
        this.toolLoadingRegistry = [];
      }
      if (payload && Array.isArray(payload.skills_catalog)) {
        this.skillsCatalog = payload.skills_catalog
          .map((item: { id?: string; label?: string; description?: string } = {}) => ({
            id: typeof item.id === 'string' ? item.id : String(item.id ?? ''),
            label:
              (item.label && String(item.label)) ||
              (typeof item.id === 'string' ? item.id : String(item.id ?? '')),
            description: typeof item.description === 'string' ? item.description : undefined
          }))
          .filter((item: { id: string }) => !!item.id);
      } else {
        this.skillsCatalog = [];
      }
    },
    clearFeedback() {
      // Focusing or editing another field does not confirm a failed save.
      this.status = '';
    },
    async toggleEnabled() {
      if (this.toggleUpdating) {
        return;
      }
      const newValue = !this.form.enabled;
      const previousValue = this.form.enabled;
      this.toggleUpdating = true;
      this.status = '';
      this.form.enabled = newValue;
      try {
        this.scheduleAutoSave('enabled');
        const outcome = await this.flushAutoSave();
        if (!outcome || !outcome.ok) {
          throw new Error(outcome?.error || t('stores.updateFailed'));
        }
        this.applyPersonalizationMeta(outcome.result);
        const statusLabel = newValue ? t('stores.enabled') : t('stores.disabled');
        this.status = statusLabel;
        setTimeout(() => {
          if (this.status === statusLabel) {
            this.status = '';
          }
        }, 2000);
      } catch (error: any) {
        this.form.enabled = previousValue;
        if (pendingAutoSave.get('enabled') === newValue) {
          pendingAutoSave.delete('enabled');
        }
        this.error = error?.message || t('stores.updateFailed');
      } finally {
        this.toggleUpdating = false;
      }
    },
    updateConversationFontFamily(value: string) {
      if ((value !== 'serif' && value !== 'sans-serif') || value === conversationFontFamily.value)
        return;
      selectConversationFontFamily(value);
      this.updateField({ key: 'conversation_font_family', value });
    },
    updateConversationFontSize(value: string) {
      const next = normalizeConversationFontSize(value);
      if (next === conversationFontSize.value) return;
      selectConversationFontSize(next);
      this.updateField({ key: 'conversation_font_size', value: next });
    },
    updateField(payload: { key: keyof PersonalForm; value: any }) {
      if (!payload || !payload.key) {
        return;
      }
      this.form = {
        ...this.form,
        [payload.key]: payload.value
      };
      if (payload.key === 'stacked_hide_borders') {
        persistStackedHideBorders(!!payload.value);
      }
      if (payload.key === 'minimal_expand_height_limited') {
        persistMinimalExpandHeightLimited(!!payload.value);
      }
      this.clearFeedback();
      this.scheduleAutoSave(payload.key);
    },
    replacePinnedConversation(workspaceId: string, id: string, destination?: PinnedConversation) {
      const current = this.form.sidebar_pinned_conversations;
      const index = current.findIndex(
        (pin) => pin.workspace_id === workspaceId && pin.conversation_id === id
      );
      if (index === -1) return;
      const next = [...current];
      next.splice(index, 1, ...(destination ? [destination] : []));
      this.updateField({ key: 'sidebar_pinned_conversations', value: next });
    },
    /** 记一次修改，按「停手 1s / 连续修改最长 3s」合并保存（见 utils/saveQueue.ts） */
    scheduleAutoSave(key: keyof PersonalForm) {
      pendingAutoSave.set(key, this.form[key]);
      if (!autoSaveQueue) {
        autoSaveQueue = createSaveQueue<AutoSaveOutcome>({
          run: (context) => this.performAutoSave(context)
        });
        bindAutoSaveLifecycle(autoSaveQueue);
      }
      autoSaveQueue.schedule();
    },
    /** 立即发出积压修改（切换设置分区、即时生效的开关等）；无积压时返回 undefined */
    flushAutoSave(): Promise<AutoSaveOutcome | undefined> {
      return autoSaveQueue ? autoSaveQueue.flush() : Promise.resolve(undefined);
    },
    /** 发送本轮变更，保留请求期间产生的下一轮修改。 */
    async performAutoSave(context: SaveRunContext): Promise<AutoSaveOutcome> {
      const patch = new Map(pendingAutoSave);
      pendingAutoSave.clear();
      const fontSize = patch.get('conversation_font_size');
      if (typeof fontSize === 'number' && fontSize !== conversationFontSize.value) {
        patch.delete('conversation_font_size');
      }
      const fontFamily = patch.get('conversation_font_family');
      if (fontFamily !== undefined && fontFamily !== conversationFontFamily.value) {
        patch.delete('conversation_font_family');
      }
      if (!patch.size) return { ok: true, result: {} };
      this.saving = true;
      try {
        const body = JSON.stringify(Object.fromEntries(patch));
        const resp = await fetch('/api/personalization', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body,
          keepalive:
            context.keepalive && new TextEncoder().encode(body).length <= KEEPALIVE_BODY_LIMIT
        });
        const result = await resp.json();
        if (!resp.ok || !result.success) {
          throw new Error(result.error || t('stores.autoSaveFailed'));
        }
        if (typeof fontSize === 'number' && patch.has('conversation_font_size')) {
          confirmConversationFontSizeSaved(fontSize);
        }
        if (
          (fontFamily === 'serif' || fontFamily === 'sans-serif') &&
          patch.has('conversation_font_family')
        ) {
          confirmConversationFontFamilySaved(fontFamily);
        }
        this.error = typeof result.skill_sync_warning === 'string' ? result.skill_sync_warning : '';
        return { ok: true, result };
      } catch (error: any) {
        for (const [key, value] of patch) {
          if (!pendingAutoSave.has(key)) {
            pendingAutoSave.set(key, value);
          }
        }
        const message = error?.message || t('stores.autoSaveFailed');
        this.error = message;
        return { ok: false, error: message };
      } finally {
        this.saving = false;
      }
    },
    setRecentConversationsPromptLimit(value: number | null) {
      const target =
        value === null || typeof value === 'undefined'
          ? DEFAULT_RECENT_CONVERSATIONS_PROMPT_LIMIT
          : this.normalizeRecentConversationsPromptLimit(value);
      this.form = {
        ...this.form,
        recent_conversations_prompt_limit: target
      };
      this.clearFeedback();
      this.scheduleAutoSave('recent_conversations_prompt_limit');
    },
    setProjectMemoryInjectLimit(value: number | null) {
      // null = 无上限
      const target =
        value === null || typeof value === 'undefined'
          ? null
          : this.normalizeProjectMemoryInjectLimit(value);
      this.form = {
        ...this.form,
        project_memory_inject_limit: target
      };
      this.clearFeedback();
      this.scheduleAutoSave('project_memory_inject_limit');
    },
    restoreProjectMemoryInjectLimit() {
      this.form = {
        ...this.form,
        project_memory_inject_limit: DEFAULT_PROJECT_MEMORY_INJECT_LIMIT
      };
      this.clearFeedback();
      this.scheduleAutoSave('project_memory_inject_limit');
    },
    setDefaultToolCategory(categoryId: string, enabled: boolean) {
      const category = this.toolCategories.find((item) => item.id === categoryId);
      if (!category || category.lockedState !== null) return;
      const off = new Set(this.form.disabled_tool_categories);
      const on = new Set(this.form.enabled_tool_categories);
      if (enabled) {
        off.delete(categoryId);
        on.add(categoryId);
      } else {
        on.delete(categoryId);
        off.add(categoryId);
      }
      this.form = {
        ...this.form,
        disabled_tool_categories: [...off],
        enabled_tool_categories: [...on]
      };
      this.clearFeedback();
      this.scheduleAutoSave('disabled_tool_categories');
      this.scheduleAutoSave('enabled_tool_categories');
      void this.flushAutoSave();
    },
    toggleSkill(skillId: string) {
      if (!skillId) {
        return;
      }
      const current = new Set(this.form.enabled_skills || []);
      if (current.has(skillId)) {
        current.delete(skillId);
      } else {
        current.add(skillId);
      }
      this.form = {
        ...this.form,
        enabled_skills: Array.from(current)
      };
      this.clearFeedback();
      this.scheduleAutoSave('enabled_skills');
    },
    setDefaultRunMode(mode: RunMode | null) {
      let target: RunMode | null = null;
      if (typeof mode === 'string' && RUN_MODE_OPTIONS.includes(mode as RunMode)) {
        target = mode as RunMode;
      }
      this.form = {
        ...this.form,
        default_run_mode: target
      };
      this.clearFeedback();
      this.scheduleAutoSave('default_run_mode');
    },
    setDefaultReasoningEffort(effort: ReasoningEffort | null) {
      let target: ReasoningEffort | null = null;
      if (
        typeof effort === 'string' &&
        REASONING_EFFORT_OPTIONS.includes(effort as ReasoningEffort)
      ) {
        target = effort as ReasoningEffort;
      }
      this.form = {
        ...this.form,
        default_reasoning_effort: target
      };
      this.clearFeedback();
      this.scheduleAutoSave('default_reasoning_effort');
    },
    setDefaultPermissionMode(mode: PermissionMode) {
      const allowed: PermissionMode[] = ['readonly', 'approval', 'auto_approval', 'unrestricted'];
      const target = allowed.includes(mode) ? mode : 'unrestricted';
      this.form = {
        ...this.form,
        default_permission_mode: target
      };
      this.clearFeedback();
      this.scheduleAutoSave('default_permission_mode');
    },
    setDefaultWorkMode(mode: WorkMode) {
      const allowed: WorkMode[] = ['plan', 'ask', 'execute'];
      const target = allowed.includes(mode) ? mode : 'plan';
      this.form = {
        ...this.form,
        default_work_mode: target
      };
      this.clearFeedback();
      this.scheduleAutoSave('default_work_mode');
    },
    setVersioningRestoreMode(_mode: 'overwrite') {
      // 当前仅支持 overwrite 一种恢复模式，入参保留用于未来扩展，此处显式忽略
      void _mode;
      const target: 'overwrite' = 'overwrite';
      this.form = {
        ...this.form,
        versioning_restore_mode: target
      };
      this.clearFeedback();
      this.scheduleAutoSave('versioning_restore_mode');
    },
    setDefaultModel(model: string | null) {
      const modelStore = useModelStore();
      const allowed = new Set((modelStore.models || []).map((m) => m.key));
      const target = typeof model === 'string' && allowed.has(model) ? model : null;
      this.form = {
        ...this.form,
        default_model: target
      };
      this.clearFeedback();
      this.scheduleAutoSave('default_model');
    },
    /** 模型可见性（用户级）：更新 hidden_models 并同步 model store 过滤，走防抖自动保存 */
    setHiddenModels(keys: string[]) {
      const target = Array.isArray(keys)
        ? keys.filter((k): k is string => typeof k === 'string' && !!k.trim())
        : [];
      this.form = {
        ...this.form,
        hidden_models: target
      };
      useModelStore().setHiddenModels(target);
      this.clearFeedback();
      this.scheduleAutoSave('hidden_models');
    },
    setImageCompression(mode: string) {
      const allowed = ['original', '1080p', '720p', '540p'];
      if (!allowed.includes(mode)) return;
      this.form = {
        ...this.form,
        image_compression: mode
      };
      this.clearFeedback();
      this.scheduleAutoSave('image_compression');
    },
    applyTonePreset(preset: string) {
      if (!preset) {
        return;
      }
      this.form = {
        ...this.form,
        tone: preset
      };
      this.clearFeedback();
      this.scheduleAutoSave('tone');
    },
    updateConsiderations(value: string) {
      this.form = {
        ...this.form,
        considerations: value
      };
      this.clearFeedback();
      this.scheduleAutoSave('considerations');
    },
    async logout() {
      try {
        await (window as any).ensureCsrfToken?.();
        const resp = await fetch('/logout', {
          method: 'POST',
          credentials: 'same-origin',
          cache: 'no-store'
        });
        let payload: any = null;
        try {
          payload = await resp.json();
        } catch (_err) {
          payload = null;
        }
        if (resp.ok && (!payload || payload.success !== false)) {
          browserLocation.replace(`/login?logged_out=1&ts=${Date.now()}`);
          return;
        }
        // 接口失败时，走 GET /logout 做兜底清理
        browserLocation.replace(`/logout?ts=${Date.now()}`);
      } catch (error: any) {
        console.error('退出登录失败:', error);
        this.error = error?.message || t('stores.logoutFailedRetry');
        // 兜底：直接访问 GET /logout
        browserLocation.replace(`/logout?ts=${Date.now()}`);
      }
    },
    persistExperiments() {
      if (typeof window === 'undefined' || !window.localStorage) {
        return;
      }
      try {
        window.localStorage.setItem(EXPERIMENT_STORAGE_KEY, JSON.stringify(this.experiments));
      } catch (error) {
        console.warn('写入实验功能设置失败：', error);
      }
    },
    setBlockDisplayMode(mode: BlockDisplayMode) {
      this.experiments = {
        ...this.experiments,
        blockDisplayMode: mode
      };
      this.persistExperiments();
      this.form = {
        ...this.form,
        block_display_mode: mode
      };
      this.scheduleAutoSave('block_display_mode');
    },
    setCompactMessageDisplay(mode: CompactMessageDisplay) {
      const target: CompactMessageDisplay =
        mode === 'full' || mode === 'brief' || mode === 'hidden' ? mode : 'hide_all';
      this.form = {
        ...this.form,
        compact_message_display: target
      };
      // 同步旧版 localStorage 镜像，保持兼容并避免迁移逻辑回写旧值
      this.experiments = {
        ...this.experiments,
        compactMessageDisplay: target
      };
      this.persistExperiments();
      this.clearFeedback();
      // 持久化到后端配置文件（即时保存，并入统一保存队列）
      this.scheduleAutoSave('compact_message_display');
      void this.flushAutoSave();
    }
  }
});
