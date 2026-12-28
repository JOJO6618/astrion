import 'dart:convert';

import 'entities.dart';
import 'web_tool_status.g.dart';
import 'wire.dart';

// These are display-only transformations. The caller retains the original
// Host data for approvals, model replay and execution.
final _serialized = RegExp(r'^\[?\s*\{\s*"[^"]+"\s*:');
final _credentials = RegExp(
  r'''(?:^|\b)(?:authorization|(?:set[-_])?cookie|(?:x[-_])?api[-_]?key|access[-_]?token|refresh[-_]?token|auth[-_]?token|token|client[-_]?secret|secret|password|passwd|signature|x-amz-signature)\b["']?\s*(?:[:=]\s*|\s+)(?:(?:basic|bearer)\s+)?(?:"[^"]*"|'[^']*'|[^\s&"',;]+)''',
  caseSensitive: false,
);
final _bearer = RegExp(r'\bBearer\s+[\w\.\-~+/=]+', caseSensitive: false);
final _urlPassword = RegExp(r'(?<=://)[^/\s@:]+:[^/\s@]+@');
final _dataUrl = RegExp(r'^data:', caseSensitive: false);
String _visible(String value) {
  final start = value.trimLeft();
  if (_dataUrl.hasMatch(start) || _serialized.hasMatch(start)) return '';
  return value
      .replaceAll(_credentials, '•••')
      .replaceAll(_bearer, '•••')
      .replaceAll(_urlPassword, '');
}

/// The Host stores both text and structured results (including nested JSON
/// strings in MCP content). Keep user-facing output, never stringify envelopes.
Object? toolValue(Object? value) {
  if (value is! String) return value;
  final trimmed = value.trimLeft();
  if (!trimmed.startsWith('{') && !trimmed.startsWith('[')) return value;
  try {
    return jsonDecode(trimmed);
  } on FormatException {
    // A truncated serialized tool envelope is not useful prose. Plain source
    // code, directory listings and compiler output remain readable.
    if (_serialized.hasMatch(trimmed)) return const <String, dynamic>{};
    return value;
  }
}

String _kind(String name) {
  if (name.startsWith('browser_') || name.startsWith('web_')) return 'web';
  if (name.startsWith('git_')) return 'git';
  if (name.contains('agent') || name == 'ask_master') return 'agent';
  if (name.contains('memory')) return 'memory';
  if (name.startsWith('todo_')) return 'plan';
  if (name.startsWith('terminal_')) return 'command';
  return switch (name) {
    'read_file' || 'read_skill' || 'conversation_review' => 'read',
    'write_file' ||
    'edit_file' ||
    'create_file' ||
    'create_folder' ||
    'delete_file' ||
    'rename_file' => 'write',
    'list_directory' ||
    'list_files' ||
    'list_remote_workspaces' ||
    'list_dir' => 'list',
    'run_command' => 'command',
    'extract_webpage' || 'save_webpage' => 'web',
    'view_image' ||
    'read_mediafile' ||
    'view_video' ||
    'vlm_analyze' ||
    'ocr_image' => 'image',
    'submit_plan' => 'plan',
    'search_files' ||
    'search_skills' ||
    'conversation_search' ||
    'grep' ||
    'glob' => 'search',
    _ => name.startsWith('search_') ? 'search' : 'other',
  };
}

String _verb(String name, String category) => switch (name) {
  'web_search' => local('搜索网页', 'Search the web'),
  'extract_webpage' => local('阅读网页', 'Read page'),
  'save_webpage' => local('保存网页', 'Save page'),
  'read_skill' => local('阅读技能', 'Read skill'),
  'search_skills' => local('查找技能', 'Find skills'),
  'ask_user' => local('向你提问', 'Ask a question'),
  'read_file' => local('读取', 'Read'),
  'edit_file' => local('编辑', 'Edit'),
  'write_file' => local('写入', 'Write'),
  'delete_file' => local('删除', 'Delete'),
  'rename_file' => local('重命名', 'Rename'),
  'create_folder' => local('创建目录', 'Create folder'),
  'create_file' => local('新建文件', 'Create file'),
  'create_sub_agent' => local('启动子智能体', 'Start agent'),
  'get_sub_agent_status' => local('查看子智能体', 'Check agent'),
  'send_message_to_sub_agent' => local('发送消息', 'Message agent'),
  'submit_plan' => local('提交计划', 'Submit plan'),
  'load_tools' => local('加载工具', 'Load tools'),
  'sleep' => local('等待', 'Wait'),
  'enter_worktree' || 'exit_worktree' => local('切换工作树', 'Switch worktree'),
  _ => switch (category) {
    'image' => local('查看媒体', 'View media'),
    'search' => local('搜索', 'Search'),
    'list' => local('查看目录', 'List directory'),
    'read' => local('查看', 'Read'),
    'agent' => local('协调智能体', 'Coordinate agent'),
    'plan' => local('更新计划', 'Update plan'),
    'memory' => local('访问记忆', 'Access memory'),
    'command' => local('执行', 'Run'),
    'git' => local('查看版本记录', 'Review version history'),
    'web' => local('浏览', 'Browse'),
    _ => name,
  },
};

String _first(Row record, List<String> keys) {
  for (final key in keys) {
    final value = record[key];
    if (value is String && value.trim().isNotEmpty) {
      final visible = _visible(value);
      if (visible.trim().isNotEmpty) return visible;
    }
  }
  return '';
}

String _singleLine(String value) {
  final line = value.replaceAll(RegExp(r'\s+'), ' ').trim();
  return line.length > 110
      ? '${String.fromCharCodes(line.runes.take(108))}…'
      : line;
}

String _target(String category, Row args, Row result) {
  final keys = switch (category) {
    'read' ||
    'write' ||
    'image' ||
    'list' => ['file_path', 'path', 'filename', 'directory', 'skill_name'],
    'web' => ['query', 'q', 'url', 'title'],
    'command' => ['command'],
    'agent' => ['name', 'agent_name', 'display_name'],
    'plan' => ['overview', 'plan_file', 'task'],
    _ => [
      'query',
      'q',
      'name',
      'title',
      'question',
      'path',
      'file_path',
      'url',
      'pattern',
    ],
  };
  final primary = _first(args, keys);
  if (primary.isNotEmpty) return primary;
  final keywords = strings(args['keywords']);
  if (keywords.isNotEmpty) return keywords.map(_visible).join(' / ');
  return _first(result, keys);
}

String _content(Object? raw, {int depth = 0}) {
  if (depth > 6 || raw == null) return '';
  final value = toolValue(raw);
  if (value is String) return _visible(value);
  if (value is num) return value.toString();
  if (value is List) {
    return value
        .map((e) => _content(e, depth: depth + 1))
        .where((s) => s.trim().isNotEmpty)
        .join('\n');
  }
  final data = row(value);
  if (data.isEmpty) return '';
  if (const {
    'image',
    'audio',
    'video',
    'image_url',
    'input_image',
  }.contains(data['type'])) {
    return '';
  }
  final parts = <String>{};
  void add(Object? x) {
    final s = _content(x, depth: depth + 1);
    if (s.trim().isNotEmpty) parts.add(s);
  }

  void include(List<String> keys) {
    for (final key in keys) {
      if (data[key] != null) add(data[key]);
    }
  }

  final start =
      data['start_line'] ?? data['line_start'] ?? data['start'] ?? data['line'];
  final end = data['end_line'] ?? data['line_end'] ?? data['end'];
  if (start is num) {
    parts.add(end is num && start != end ? 'L$start–$end' : 'L$start');
  }
  include([
    'title',
    'name',
    'device_name',
    'workflow_name',
    'skill_name',
    'url',
    'path',
    'file',
    'old_path',
    'new_path',
    'snippet',
    'snippets',
    'description',
    'error',
    'error_message',
    'stderr',
    'warning',
    'warnings',
  ]);
  final primary = parts.length;
  include([
    'output',
    'stdout',
    'text',
    'content',
    'answer',
    'answer_text',
    'analysis',
    'ocr_text',
    'summary',
    'final_result',
    'diff',
    'explanation',
  ]);
  if (parts.length == primary) {
    include([
      'result',
      'results',
      'matches',
      'windows',
      'ranges',
      'segments',
      'files',
      'items',
      'entries',
      'todo_list',
      'tasks',
      'tools',
      'agents',
      'devices',
      'workspaces',
      'workflows',
      'plan',
      'plans',
      'definition',
      'downloads',
      'notes',
      'snapshot',
      'structuredContent',
      'structured_content',
      'records',
      'data',
    ]);
  }
  final fn = row(data['function']);
  if (fn.isNotEmpty) {
    add(fn['name']);
    add(str(fn['description']).split('\n').first);
  }
  if (data['replacements'] is num) {
    final n = data['replacements'];
    parts.add(local('替换 $n 处', 'Replacements $n'));
  }
  if (parts.length == primary || data['success'] == false) {
    include(['message', 'reason', 'detail']);
  }
  final code = data['exit_code'] ?? data['returncode'];
  if (code is num && code != 0) {
    parts.add(local('退出码 $code', 'Exit code $code'));
  }
  if (data['truncated'] == true) parts.add(local('输出已截断', 'Output truncated'));
  return parts.join('\n');
}

typedef _StatusText = (String, String);

// Resolve the operation once. The long-lived UI callback keeps only localized
// labels, never the raw arguments, attachments or potentially large result.
String Function() _statusLabel(
  _StatusText text, [
  _StatusText fallback = webExecutingTool,
]) => () {
  final value = local(text.$1, text.$2);
  if (value.isNotEmpty) return value;
  final backup = local(fallback.$1, fallback.$2);
  return backup.isNotEmpty
      ? backup
      : local(webExecutingTool.$1, webExecutingTool.$2);
};

String Function() _waitingToolLabel(
  ToolDetail detail,
  Row tool,
  String status,
) {
  if (status == 'hinted') {
    return _statusLabel((
      webHintedStatus.$1.replaceAll('{name}', detail.name),
      webHintedStatus.$2.replaceAll('{name}', detail.name),
    ));
  }
  if (detail.name == 'computer_use') {
    final args = row(toolValue(tool['arguments'] ?? tool['args']));
    final snapshot = row(toolValue(tool['argumentSnapshot']));
    final argumentAction = _first(args, ['action']);
    final action = argumentAction.isNotEmpty
        ? argumentAction
        : _first(snapshot, ['action']);
    return _statusLabel(
      action.isEmpty
          ? webComputerTitle
          : webComputerActions[action] ?? (action, action),
    );
  }
  if (status == 'running' &&
      (detail.name == 'read_file' || detail.name == 'read_skill')) {
    final args = row(toolValue(tool['arguments'] ?? tool['args']));
    final snapshot = row(toolValue(tool['argumentSnapshot']));
    final snapshotType = _first(snapshot, ['type']);
    final readType =
        (snapshotType.isNotEmpty ? snapshotType : _first(args, ['type']))
            .toLowerCase();
    final key = switch (readType) {
      'search' => '__readSearch',
      'extract' => '__readExtract',
      _ => null,
    };
    if (key != null) return _statusLabel(webRunningStatus[key]!);
  }
  final texts = status == 'preparing' ? webPreparingStatus : webRunningStatus;
  final key = detail.name.startsWith('mcp__') ? 'mcpTool' : detail.name;
  final candidate =
      texts[key] ?? (key.startsWith('browser_') ? texts['__browser'] : null);
  final fallback = texts['fallback']!;
  return _statusLabel(candidate ?? fallback, fallback);
}

String Function() localizedToolLabel(
  ToolDetail detail,
  Row tool, {
  required bool active,
}) {
  final status = str(tool['status'], detail.status).toLowerCase();
  if (active && const {'hinted', 'preparing', 'running'}.contains(status)) {
    // Match the desktop summary: never show a partial streaming intent.
    final ready =
        tool['intent_complete'] == true ||
        (!tool.containsKey('intent_complete') &&
            status != 'preparing' &&
            status != 'hinted');
    if (!ready || detail.intent.isEmpty) {
      return _waitingToolLabel(detail, tool, status);
    }
  }
  return () => toolLabel(detail);
}

String toolLabel(ToolDetail detail) {
  if (detail.intent.isNotEmpty) return detail.intent;
  final kind = detail.category;
  final target = detail.target;
  final title = _verb(detail.name, kind);
  final shortTarget = const {'read', 'write', 'image'}.contains(kind)
      ? target.split(RegExp(r'[/\\]')).last
      : target;
  return _singleLine(kind == 'other' ? title : '$title $shortTarget'.trim());
}

({ToolDetail detail, String text, bool failed, bool streaming}) toolDescription(
  Row tool,
) {
  final rawName = _first(tool, ['name', 'tool_name']);
  final name = rawName.isEmpty ? local('工具', 'Tool') : rawName;
  final kind = _kind(name);
  final args = row(toolValue(tool['arguments'] ?? tool['args']));
  final value = toolValue(tool['result']);
  final result = row(value);
  final target = _target(kind, args, result);
  final intent = _first(tool, ['intent_full', 'intent_rendered']);
  final status = str(
    result['status'],
    str(tool['status'], value == null ? 'running' : 'completed'),
  );
  final pending = const {
    'hinted',
    'preparing',
    'running',
    'pending',
    'pending_approval',
    'awaiting_approval',
    'awaiting_user_answer',
    'awaiting_plan_approval',
  }.contains(status);
  final failed =
      !pending &&
      (result['success'] == false ||
          const {'failed', 'error', 'rejected', 'denied'}.contains(status) ||
          (result['exit_code'] is num && result['exit_code'] != 0));
  final streaming =
      pending ||
      (tool['result'] == null &&
          !failed &&
          !const {
            'stopped',
            'cancelled',
            'succeeded',
            'completed',
            'done',
            'interrupted',
          }.contains(status));
  var output = _content(value);
  if (output.isEmpty && !streaming && !failed && value != null) {
    // Do not enumerate unknown map keys. Custom tools often return provider
    // metadata, request headers, schemas, or references to private assets.
    final list = value is List
        ? value
        : [
            result['items'],
            result['records'],
            result['results'],
            result['data'],
          ].whereType<List>().firstOrNull;
    if (list != null) {
      final n = list.length;
      output = local('共 $n 条结果', 'Results $n');
    } else if (kind == 'other' ||
        result.isNotEmpty && result['success'] == null) {
      output = local('已收到工具结果', 'Tool result received');
    }
  }
  final detail = ToolDetail(
    name: name,
    category: kind,
    target: target,
    intent: _singleLine(intent.isNotEmpty ? intent : _first(args, ['intent'])),
    output: output,
    status: status,
  );
  final text = [
    if (target.isNotEmpty) target,
    if (args['start_line'] is num)
      'L${args['start_line']}${args['end_line'] is num ? '–${args['end_line']}' : ''}',
    if (output.isNotEmpty && output != target) output,
    if (failed && output.isEmpty)
      local('未能完成这项操作', 'The tool did not complete.'),
  ].join('\n\n');
  return (detail: detail, text: text, failed: failed, streaming: streaming);
}
