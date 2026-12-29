import 'entities.dart';
import 'wire.dart';

String messageSource(Row item) {
  final m = row(item['metadata']);
  final raw =
      optional(m['message_source']) ??
      optional(m['source']) ??
      optional(item['message_source']) ??
      optional(item['source']);
  if (raw != null && raw.trim().isNotEmpty) return raw.trim().toLowerCase();
  final auto = str(m['auto_message_type'], str(item['auto_message_type']));
  if (auto.startsWith('multi_agent_')) return 'multi_agent_notice';
  if (m['runtime_guidance'] == true && m['runtime_injected'] != true) {
    return 'guidance';
  }
  if (m['is_auto_generated'] == true ||
      m['runtime_injected'] == true ||
      m['starts_work'] == false ||
      auto.isNotEmpty ||
      _visibility(item) == 'compact') {
    return 'notify';
  }
  return 'user';
}

String _visibility(Row item) {
  final meta = row(item['metadata']);
  return str(
    meta['visibility'],
    str(row(meta['ui'])['visibility'], str(item['visibility'])),
  ).toLowerCase();
}

bool hiddenMessage(Row message) {
  final m = row(message['metadata']);
  if (m['hidden'] == true ||
      message['hidden'] == true ||
      m['system_injected_image'] == true ||
      m['system_injected_video'] == true ||
      m['system_injected_audio'] == true) {
    return true;
  }
  final source = messageSource(message);
  if (source == 'guidance') return false;
  if (const {'hidden', 'internal'}.contains(_visibility(message))) return true;
  if (message['role'] != 'user') return false;
  if (source == 'notify' &&
      (m['runtime_mode_notice'] == true ||
          message['runtime_mode_notice'] == true)) {
    return true;
  }
  return const {
    'initial_context',
    'conversation_idle_notice',
    'runtime_notice',
    'media_paths',
    'file_paths',
    'skill',
    'goal_prompt',
    'ultra_mode',
    'system_prompt',
    'system_context',
  }.contains(source);
}

bool _startsWork(Row item, String source) {
  final meta = row(item['metadata']);
  for (final flag in [
    meta['starts_work'],
    row(meta['ui'])['starts_work'],
    item['starts_work'],
  ]) {
    if (flag is bool) return flag;
  }
  if (source == 'asta_dispatch') return meta['runtime_injected'] != true;
  if (const {
    'guidance',
    'goal_prompt',
    'skill',
    'compression',
    'compression_handoff',
  }.contains(source)) {
    return false;
  }
  if (row(meta['work_timer']).isNotEmpty) return true;
  if (hiddenMessage(item)) return false;
  return const {'user', 'presend', 'goal_review'}.contains(source);
}

bool interruptedMessage(Row item) {
  final meta = row(item['metadata']);
  return meta['interrupted'] == true ||
      meta['stopped'] == true ||
      const {
        'stopped',
        'interrupted',
        'cancelled',
        'failed',
      }.contains(item['status'] ?? meta['status']);
}

Duration? _elapsed(Row timer) {
  final ms = timer['duration_ms'];
  if (ms is num && ms.isFinite && ms >= 0) {
    return Duration(milliseconds: ms.round());
  }
  final from = instant(timer['started_at']), to = instant(timer['finished_at']);
  return from == null || to == null || to.isBefore(from)
      ? null
      : to.difference(from);
}

String _noticeLabel(String source) => switch (source) {
  'goal' => local('目标', 'Goal'),
  'goal_review' || 'goal_recovery' => local('目标审核', 'Goal review'),
  'multi_agent_notice' || 'sub_agent' => local('子智能体通知', 'Agent update'),
  'background_command' => local('后台任务', 'Background task'),
  'workflow' => local('工作流', 'Workflow'),
  'git_review' => local('代码评审', 'Code review'),
  'git_worktree_change' => local('切换工作树', 'Worktree changed'),
  'schedule' => local('定时任务', 'Scheduled task'),
  'asta_dispatch' => 'Asta',
  'chat_handoff' => local('来自 Chat 的任务', 'Task from Chat'),
  _ => local('系统通知', 'System notification'),
};

// Only unwrap Host envelopes *after* metadata identified an automatic message.
// A pasted <...> or a JSON document in a human prompt remains untouched.
final _envelope = RegExp(
  r'^(?:来自\s+(.+?)\s+的[^\n]+|From\s+(.+?)\s*:\s*[^\n]+)\nid:\s*\S+\n\n<[^\n]+>\n<(\w+)[^>]*>\n([\s\S]*?)\n</\3>\n</[^\n]+>\s*$',
);
final _prefix = RegExp(r'^\[(?:系统通知|System notice)\|[^\]\r\n]+\]\r?\n');

ChatItem userMessage(
  Row item, {
  required String id,
  required String messageId,
  required String text,
  required List<ChatFile> files,
  required List<String> versions,
  DateTime? time,
}) {
  final meta = row(item['metadata']);
  final source = messageSource(item);
  final multi =
      source == 'multi_agent_notice' ||
      str(
        meta['auto_message_type'],
        str(item['auto_message_type']),
      ).startsWith('multi_agent_');
  final timer = row(meta['work_timer']);
  final elapsed = _elapsed(timer);
  final starts = _startsWork(item, source);
  final stopped = interruptedMessage(item) || interruptedMessage(timer);
  if (hiddenMessage(item)) {
    return ChatItem(
      id: 'boundary:$messageId',
      role: 'boundary',
      text: '',
      messageId: messageId,
      source: source,
      time: time,
      startsWork: starts,
      elapsed: elapsed,
      interrupted: stopped,
    );
  }
  if (!multi && const {'user', 'guidance', 'presend'}.contains(source)) {
    return ChatItem(
      id: id,
      role: 'user',
      messageId: messageId,
      source: source,
      time: time,
      startsWork: starts,
      category: source == 'guidance' && meta['guidance_lead_in'] == true
          ? 'guidanceLeadIn'
          : null,
      elapsed: elapsed,
      interrupted: stopped,
      text: source == 'guidance'
          ? str(meta['runtime_guidance_original'], text)
          : text,
      files: files,
      versions: versions,
      version: versions.indexOf(messageId).clamp(0, versions.length),
    );
  }
  if (source == 'compression' || source == 'compression_handoff') {
    return ChatItem(
      id: 'compression:$messageId',
      role: 'thinking',
      source: source,
      category: 'compression',
      localizedLabel: () => local('上下文摘要', 'Context summary'),
      text: str(meta['summary_text'], text),
      time: time,
    );
  }
  final visibility = _visibility(item);
  final compact =
      visibility == 'compact' ||
      (visibility.isEmpty &&
          const {
            'goal_review',
            'sub_agent',
            'background_command',
            'workflow',
          }.contains(source));
  final match = multi ? _envelope.firstMatch(text.trim()) : null;
  final name =
      optional(meta['multi_agent_display_name']) ??
      match?.group(1) ??
      match?.group(2);
  final body =
      match?.group(4) ??
      str(meta['runtime_guidance_original'], text.replaceFirst(_prefix, ''));
  return ChatItem(
    id: 'notice:$messageId',
    role: 'notice',
    messageId: messageId,
    source: source,
    multiAgent: multi,
    category: compact ? 'compact' : 'notice',
    localizedLabel: () => name ?? _noticeLabel(source),
    text: body,
    time: time,
    elapsed: elapsed,
    startsWork: starts,
    interrupted: stopped,
    files: files,
  );
}
