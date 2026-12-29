import 'dart:convert';
import 'dart:math';
import 'dart:ui' show PlatformDispatcher;

import 'package:crypto/crypto.dart';

import '../language.dart';
import 'entities.dart';
export '../language.dart' show setConversationLocale;

typedef Row = Map<String, dynamic>;

/// Compare decoded, immutable wire values without serializing the document.
/// In particular, an absent field is different from an explicit null.
bool sameWire(Object? a, Object? b) {
  if (identical(a, b)) return true;
  if (a is Map && b is Map) {
    if (a.length != b.length) return false;
    for (final key in a.keys) {
      if (!b.containsKey(key) || !sameWire(a[key], b[key])) return false;
    }
    return true;
  }
  if (a is List && b is List) {
    if (a.length != b.length) return false;
    for (var i = 0; i < a.length; i++) {
      if (!sameWire(a[i], b[i])) return false;
    }
    return true;
  }
  return a.runtimeType == b.runtimeType && a == b;
}

String get conversationLanguage =>
    selectedLanguage ?? PlatformDispatcher.instance.locale.languageCode;
String local(String zh, String en) => conversationLanguage == 'zh' ? zh : en;
Row row(Object? value) => value is Row ? value : const {};
Iterable<Row> rows(Object? value) =>
    value is List ? value.whereType<Row>() : const Iterable.empty();
List<String> strings(Object? value) =>
    value is List ? value.whereType<String>().toList() : const [];
String str(Object? value, [String fallback = '']) =>
    value is String && value.isNotEmpty ? value : fallback;
String? optional(Object? value) =>
    value is String && value.isNotEmpty ? value : null;
String pathPart(String id) => Uri.encodeComponent(id);
int number(Object? value, [int fallback = 0]) =>
    value is num ? value.toInt() : fallback;
DateTime? instant(Object? value) {
  if (value is String) return DateTime.tryParse(value)?.toLocal();
  if (value is! num || !value.isFinite || value.abs() > 8640000000000000) {
    return null;
  }
  return DateTime.fromMillisecondsSinceEpoch(
    (value.abs() < 1e11 ? value * 1000 : value).round(),
  );
}

String uuid() {
  final random = Random.secure();
  final bytes = List.generate(16, (_) => random.nextInt(256));
  bytes[6] = bytes[6] & 0x0f | 0x40;
  bytes[8] = bytes[8] & 0x3f | 0x80;
  final hex = bytes.map((e) => e.toRadixString(16).padLeft(2, '0')).join();
  return [
    hex.substring(0, 8),
    hex.substring(8, 12),
    hex.substring(12, 16),
    hex.substring(16, 20),
    hex.substring(20),
  ].join('-');
}

String pretty(Object? value) {
  if (value == null) return '';
  if (value is String) {
    if (!value.trimLeft().startsWith('{') &&
        !value.trimLeft().startsWith('[')) {
      return value;
    }
    try {
      return const JsonEncoder.withIndent('  ').convert(jsonDecode(value));
    } on FormatException {
      return value;
    }
  }
  return const JsonEncoder.withIndent('  ').convert(value);
}

String threadId(Object? raw) {
  final value = str(raw);
  return value.isNotEmpty && !value.startsWith('conv_') ? 'conv_$value' : value;
}

TaskInfo parseTask(Row item) {
  final workspace = optional(item['workspace_id']);
  final isChat = item['conversation_kind'] == 'chat' || workspace == null;
  final pending = row(item['pending']);
  final approvals = strings(pending['approval']);
  final questions = strings(pending['question']);
  final plans = strings(pending['plan']);
  return TaskInfo(
    id: str(item['run_id'], str(item['task_id'])),
    conversationId: threadId(item['conversation_id']),
    lane: isChat ? Lane.chat : Lane.agent,
    workspaceId: workspace,
    workspaceName: str(item['workspace_label']),
    // Activity titles can appear on the lock screen. Never substitute a message.
    title: str(
      str(item['title']).trim(),
      str(item['conversation_title']).trim(),
    ),
    status: str(
      item['run_status'],
      str(item['status'], item['running'] == true ? 'running' : ''),
    ),
    waiting: approvals.isNotEmpty || questions.isNotEmpty || plans.isNotEmpty,
    approvals: approvals,
    questions: questions,
    plans: plans,
    backgroundRunning: item['running'] == true,
    error: optional(item['error']),
    updatedAt: instant(item['updated_at'] ?? item['created_at']),
  );
}

List<ModelChoice> parseModels(Object? raw, {Object? chat}) {
  String identity(Row entry) => str(entry['key'], str(entry['model_key']));
  final catalog = {for (final item in rows(raw)) identity(item): item};
  final offered = chat is List ? rows(chat) : catalog.values;
  final byKey = <String, ModelChoice>{};
  for (final item in offered) {
    final key = identity(item);
    final full = catalog[key];
    if (key.isEmpty || item['visible'] == false || full?['visible'] == false) {
      continue;
    }
    // Chat exposes a subset of the catalogue and supplies only a few flags.
    // Merge by stable model key, not display name (which can repeat by account).
    byKey[key] = _model({...?full, ...item});
  }
  return byKey.values.toList(growable: false);
}

const _effortOrder = ['low', 'medium', 'high', 'xhigh', 'max'];

ModelChoice _model(Row m) {
  final key = str(m['key'], str(m['model_key']));
  final multimodal = str(m['multimodal']).split(',').map((v) => v.trim());
  // Host OAuth rows contain {effort, description}; older catalogues used strings.
  final raw = m['supported_reasoning_levels'];
  final allowed = {
    if (raw is List)
      for (final level in raw)
        level is String ? level : str(row(level)['effort']),
  };
  final levels = _effortOrder.where(allowed.contains).toList(growable: false);
  final hasEffort =
      m['supports_reasoning_effort'] == true ||
      (m['supports_reasoning_effort'] == null && levels.isNotEmpty);
  final thinking =
      m['thinking_only'] == true ||
      m['supports_thinking'] == true ||
      (m['supports_thinking'] == null && hasEffort);
  return ModelChoice(
    key: key,
    name: str(m['name'], key),
    provider: str(m['provider_name']),
    providerId: str(m['provider_id']),
    isChatgpt: m['is_chatgpt_model'] == true,
    supportsFastMode: m['supports_chatgpt_fast_mode'] == true,
    thinking: thinking,
    thinkingOnly: m['thinking_only'] == true,
    fastOnly: m['fast_only'] == true,
    images: m['supports_images'] == true || multimodal.contains('image'),
    videos:
        m['supports_videos'] == true ||
        multimodal.contains('video') ||
        m['supports_gpt_video'] == true,
    efforts: !hasEffort || !thinking || m['fast_only'] == true
        ? const []
        : levels.isEmpty
        ? _effortOrder
        : levels,
  );
}

String stamp(Row raw) =>
    sha256.convert(utf8.encode(jsonEncode(raw))).toString();

String? reviewProgress(Row action) {
  if (action['auto_review_required'] != true) return null;
  final progress = rows(action['auto_review_progress']);
  final round = progress
      .map((p) => number(p['round']))
      .where((n) => n > 0)
      .lastOrNull;
  return switch (action['auto_review_status']) {
    'approved' => local('自动审核已通过', 'Automatic review approved'),
    'rejected' => local('自动审核已拒绝', 'Automatic review rejected'),
    'error' => local('自动审核失败', 'Automatic review failed'),
    _ =>
      round != null
          ? local('自动审核中 · 第 $round 轮', 'Automatic review · Round $round')
          : local('自动审核中', 'Automatic review in progress'),
  };
}

ApprovalDetails _approvalDetails(Row action) {
  final type = str(action['approval_type']);
  final args = row(action['arguments']);
  final preview = row(action['preview']);
  // Prefer actual arguments over shortened previews, without hiding a target.
  final values = <String, dynamic>{
    ...preview,
    ...args,
    if (action['browser_site'] != null) 'browser_site': action['browser_site'],
  }..removeWhere((_, v) => v == null);
  if (args.containsKey('content')) values.remove('content_preview');
  if (type == 'full_access') values.remove('request_full_access');
  if (type == 'remote_workspace') values.remove('request');
  if (values['intent'] == values['full_access_reason']) values.remove('intent');
  final source = row(values['remote_source']);
  if (source.isNotEmpty) {
    values['remote_source'] = [
      for (final k in ['device', 'workspace', 'execution_root'])
        if (optional(source[k]) != null) source[k],
    ].join(' / ');
  }
  final edits = <({String before, String after, bool all})>[];
  final changes = args['replacements'];
  if (changes is List &&
      changes.isNotEmpty &&
      changes.every(
        (e) =>
            e is Row &&
            e['old_string'] is String &&
            e['new_string'] is String &&
            e.keys.every(
              const {'old_string', 'new_string', 'replace_all'}.contains,
            ),
      )) {
    for (final e in rows(changes)) {
      edits.add((
        before: str(e['old_string']),
        after: str(e['new_string']),
        all: e['replace_all'] == true,
      ));
    }
    values.remove('replacements');
    values.remove('edit_context');
  }
  final important = <String, String>{}, other = <String, String>{};
  for (final key in [
    'remote_source',
    'summary',
    'browser_site',
    'browser_url',
    'full_access_reason',
    'file_path',
    'path',
    'modified_files',
    'command',
    'code',
    'content',
    'content_preview',
    'replacements',
    'action',
    'target',
    'append',
  ]) {
    if (values.containsKey(key)) important[key] = pretty(values.remove(key));
  }
  for (final e in values.entries) {
    final minor = const {
      'timeout',
      'run_in_background',
      'intent',
      'output_wait',
    }.contains(e.key);
    (minor ? other : important)[e.key] = pretty(e.value);
  }
  if (important.isEmpty && edits.isEmpty) {
    important.addAll(other);
    other.clear();
  }
  return ApprovalDetails(type, important, other, edits);
}

List<PendingAction> parseActions(
  Row state,
  String? workspace,
  String? taskId, {
  String? conversation,
  void Function(String)? onAutomaticReview,
}) {
  if (taskId == null) return const [];
  final actions = <PendingAction>[];
  bool current(Row action) =>
      (conversation == null ||
          action['conversation_id'] == null ||
          threadId(action['conversation_id']) == conversation) &&
      (action['task_id'] == null || taskId == action['task_id']) &&
      (action['workspace_id'] == null || action['workspace_id'] == workspace) &&
      (action['status'] == null || action['status'] == 'pending');
  for (final action in rows(state['pending_tool_approvals']).where(current)) {
    if (action['human_approval_required'] == false ||
        action['human_decision'] != null) {
      final progress = reviewProgress(action);
      if (progress != null && optional(action['approval_id']) != null) {
        onAutomaticReview?.call(progress);
      }
      continue;
    }
    final id = str(action['approval_id']);
    if (id.isEmpty) continue;
    final type = str(action['approval_type']);
    final subject = str(action['tool_name']);
    actions.add(
      PendingAction(
        id: id,
        kind: 'tool',
        fullAccess: type == 'full_access',
        reviewProgress: reviewProgress(action),
        // Progress can advance while the panel is open. Bind the decision to
        // the original scope, requirements, arguments and all other evidence.
        stamp: stamp(
          {...action}
            ..remove('auto_review_progress')
            ..remove('auto_review_status')
            ..remove('auto_review_started_at')
            ..remove('auto_reviewed_at'),
        ),
        taskId: taskId,
        workspaceId: workspace,
        title: subject,
        approval: _approvalDetails(action),
        detail: '',
      ),
    );
  }
  for (final action in rows(state['pending_plan_approvals']).where(current)) {
    final id = str(action['approval_id']);
    if (id.isEmpty) continue;
    actions.add(
      PendingAction(
        id: id,
        kind: 'plan',
        planPath: action['plan_content_truncated'] == true
            ? optional(action['plan_file'])
            : null,
        planPrefix: action['plan_content_truncated'] == true
            ? optional(action['plan_content'])
            : null,
        stamp: stamp(action),
        taskId: taskId,
        workspaceId: workspace,
        title: str(action['summary']),
        planFile: optional(action['plan_file']),
        detail: str(action['plan_content']),
      ),
    );
  }
  for (final action in rows(state['pending_user_questions']).where(current)) {
    final id = str(action['question_id']);
    if (id.isEmpty) continue;
    final options = rows(action['options']).toList();
    final title = str(action['question']);
    final labels = [
      for (final (i, option) in options.indexed)
        if (options.where((o) => o['label'] == option['label']).length > 1)
          '${i + 1}. ${str(option['label'])}'
        else
          str(option['label']),
    ];
    actions.add(
      PendingAction(
        id: id,
        kind: 'question',
        stamp: stamp(action),
        taskId: taskId,
        workspaceId: workspace,
        title: title,
        detail: str(action['context']),
        descriptions: [for (final o in options) str(o['description'])],
        batchId: optional(action['batch_id']),
        batchIndex: number(action['batch_index'], 1),
        batchTotal: number(action['batch_total'], 1),
        options: labels,
        optionIds: options.map((o) => str(o['id'])).toList(),
        questions: [ActionQuestion(id: id, text: title, options: labels)],
      ),
    );
  }
  return actions;
}
