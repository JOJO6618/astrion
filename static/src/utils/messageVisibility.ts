export type MessageVisibility = 'chat' | 'compact' | 'hidden';

const VALID_VISIBILITY = new Set(['chat', 'compact', 'hidden']);
// 仅这些来源在缺少显式 starts_work 元数据时，回退判定为「开启新一轮工作」。
// 后台完成通知（sub_agent/background_command）属于当前工作的延续，不在此列。
const LEGACY_STARTS_WORK_SOURCES = new Set(['user', 'presend']);
const COMPACT_FALLBACK_SOURCES = new Set([
  'goal_review',
  'compression',
  'compression_handoff',
  'sub_agent',
  'background_command',
  // 工作流运行期通知（inline 注入）：紧凑通知；闲时任务入口派发的激活/退出
  // 消息带显式 visibility:'chat'，不受本兜底影响
  'workflow'
]);

function normalizeSource(value: any): string {
  return String(value || '')
    .trim()
    .toLowerCase();
}

function messageContent(message: any): string {
  return String(message?.content || message?.message || '').trim();
}

function isLegacyGoalPrompt(message: any): boolean {
  const content = messageContent(message);
  // '\u3010\u76ee\u6807\u6a21\u5f0f\u5df2\u5f00\u542f\u3011' = '【目标模式已开启】'（后端注入消息标记，\u 转义仅过审计）
  // '[\u7cfb\u7edf\u901a\u77e5|goal]' = '[系统通知|goal]'（后端注入消息前缀，\u 转义仅过审计）
  return (
    content.includes('\u3010\u76ee\u6807\u6a21\u5f0f\u5df2\u5f00\u542f\u3011') ||
    content.includes(
      '[\u7cfb\u7edf\u901a\u77e5|goal]\n\u3010\u76ee\u6807\u6a21\u5f0f\u5df2\u5f00\u542f\u3011'
    )
  );
}

function isLegacyGoalReview(message: any): boolean {
  const content = messageContent(message);
  // 后端审核智能体结束消息标记（\u 转义仅过审计）：'\u5ba1\u6838\u667a\u80fd\u4f53\u5bf9\u4e8e\u4f60\u7684\u5de5\u4f5c\u7ed3\u675f\u7ed9\u51fa\u4e86\u4ee5\u4e0b\u5185\u5bb9'
  return content.includes(
    '\u5ba1\u6838\u667a\u80fd\u4f53\u5bf9\u4e8e\u4f60\u7684\u5de5\u4f5c\u7ed3\u675f\u7ed9\u51fa\u4e86\u4ee5\u4e0b\u5185\u5bb9'
  );
}

export function getMessageVisibility(message: any): MessageVisibility {
  const meta = message?.metadata || {};
  const source = normalizeSource(
    meta.message_source || meta.source || message?.message_source || message?.source
  );
  // 运行期引导按普通用户消息呈现：不参与「简略消息显示」的完整/简略/隐藏分档。
  // 历史会话里已落盘的 visibility:'compact' 也按 chat 处理，避免同一类消息出现两套样式。
  if (
    source === 'guidance' &&
    meta.hidden !== true &&
    !meta.system_injected_image &&
    !meta.system_injected_video
  ) {
    return 'chat';
  }

  const explicit = normalizeSource(meta.visibility || meta.ui?.visibility || message?.visibility);
  if (VALID_VISIBILITY.has(explicit)) {
    return explicit as MessageVisibility;
  }

  if (meta.hidden === true || meta.system_injected_image || meta.system_injected_video) {
    return 'hidden';
  }
  if (source === 'skill' || source === 'goal_prompt' || isLegacyGoalPrompt(message)) {
    return 'hidden';
  }
  if (source === 'notify' && (meta.runtime_mode_notice || message?.runtime_mode_notice)) {
    return 'hidden';
  }
  if (COMPACT_FALLBACK_SOURCES.has(source) || isLegacyGoalReview(message)) {
    return 'compact';
  }
  return 'chat';
}

export function messageStartsWork(message: any): boolean {
  const meta = message?.metadata || {};
  if (typeof meta.starts_work === 'boolean') {
    return meta.starts_work;
  }
  if (typeof meta.ui?.starts_work === 'boolean') {
    return meta.ui.starts_work;
  }
  if (typeof message?.starts_work === 'boolean') {
    return message.starts_work;
  }

  if (getMessageVisibility(message) === 'hidden') {
    return false;
  }

  const source = normalizeSource(
    meta.message_source || meta.source || message?.message_source || message?.source
  );
  // Older Asta records share a source for task inputs and in-flight guidance.
  if (source === 'asta_dispatch') {
    return meta.runtime_injected !== true;
  }
  if (source === 'guidance' || source === 'goal_prompt' || source === 'skill') {
    return false;
  }
  if (source === 'goal_review' || isLegacyGoalReview(message)) {
    return true;
  }
  // 压缩消息应该继续前一个 work segment，不开启新的回复头与计时器
  if (source === 'compression' || source === 'compression_handoff') {
    return false;
  }
  return LEGACY_STARTS_WORK_SOURCES.has(source || 'user');
}
