import 'entities.dart';
import 'wire.dart';

bool emptyText(ChatItem m) =>
    m.role == 'assistant' && m.files.isEmpty && m.text.trim().isEmpty;

bool _step(ChatItem m) =>
    m.role == 'tool' || m.role == 'thinking' && m.category != 'compression';

/// MinimalBlocks groups the timeline, not just identical calls. A streaming
/// text placeholder becomes a real boundary only once it has visible text.
List<ChatItem> groupTools(List<ChatItem> items) {
  final rows = <ChatItem>[];
  final batch = <ChatItem>[];
  void flush() {
    if (batch.isEmpty) return;
    final first = batch.first;
    if (batch.length == 1) {
      rows.add(first);
    } else {
      final members = List<ChatItem>.unmodifiable(batch);
      final tools = members.where((i) => i.role == 'tool').toList();
      final icon = tools.firstOrNull;
      rows.add(
        ChatItem(
          id: first.id,
          role: 'toolGroup',
          text: '',
          category: icon?.category ?? icon?.tool?.category ?? 'thinking',
          tool: icon?.tool,
          children: members,
          label: _summary(members, tools),
          streaming: members.any((m) => m.streaming),
          failed: members.any((m) => m.failed),
          interrupted: members.any((m) => m.interrupted),
        ),
      );
    }
    batch.clear();
  }

  for (final item in items) {
    if (emptyText(item)) continue;
    if (_step(item)) {
      batch.add(item);
    } else {
      flush();
      rows.add(item);
    }
  }
  flush();
  return rows;
}

String _summary(List<ChatItem> steps, List<ChatItem> tools) {
  if (tools.isEmpty) {
    final finalStep = steps.last;
    final text = (finalStep.label ?? finalStep.text).trim();
    if (text.isEmpty) return local('思考过程', 'Reasoning');
    final line = text.split('\n').first;
    return line.length < 120
        ? line
        : '${String.fromCharCodes(line.runes.take(115))}…';
  }
  if (tools.length == 1 && tools.single.label?.isNotEmpty == true) {
    return tools.single.label!;
  }
  final counts = <String, int>{};
  for (final tool in tools) {
    final kind = _summaryKind(tool);
    counts[kind] = (counts[kind] ?? 0) + 1;
  }
  return [
    for (final kind in _order)
      if (counts.containsKey(kind)) toolGroupLabel(kind, counts[kind]!),
  ].join(local('，', ', '));
}

// Keep Web's category ordering stable as another tool streams in. A category
// is used only for counting, individual calls keep their original icon keys.
const _order = [
  'read',
  'skill_read',
  'image',
  'command',
  'write',
  'search',
  'web',
  'browser',
  'computer',
  'remote_list',
  'remote_switch',
  'tool_load',
  'mcp',
  'workflow_activate',
  'workflow_advance',
  'workflow',
  'todo_create',
  'todo_update',
  'schedule',
  'memory_update',
  'memory',
  'conversation',
  'sub_agent',
  'agent',
  'git',
  'git_diff',
  'worktree_enter',
  'worktree_exit',
  'wait',
  'ask',
  'plan',
  'skill',
  'settings',
  'easter_egg',
  'list',
  'other',
];

String _summaryKind(ChatItem item) {
  final name = item.tool?.name ?? '';
  final fallback = item.category ?? item.tool?.category;
  if (name.startsWith('mcp__')) return 'mcp';
  if (name.startsWith('browser_')) return 'browser';
  return switch (name) {
    'read_file' || 'git_review_read' => 'read',
    'read_skill' => 'skill_read',
    'vlm_analyze' || 'ocr_image' || 'view_image' || 'view_video' => 'image',
    'run_command' ||
    'terminal_session' ||
    'terminal_input' ||
    'terminal_snapshot' => 'command',
    'write_file' ||
    'edit_file' ||
    'create_file' ||
    'create_folder' ||
    'delete_file' ||
    'rename_file' => 'write',
    'web_search' || 'search_skills' => 'search',
    'extract_webpage' || 'save_webpage' => 'web',
    'computer_use' => 'computer',
    'list_remote_workspaces' => 'remote_list',
    'connect_remote_workspace' => 'remote_switch',
    'load_tools' => 'tool_load',
    'list_mcp_servers' => 'mcp',
    'activate_workflow' => 'workflow_activate',
    'report_workflow_stage' || 'choose_workflow_branch' => 'workflow_advance',
    'get_workflow_status' ||
    'deactivate_workflow' ||
    'list_workflows' ||
    'save_workflow' => 'workflow',
    'todo_create' => 'todo_create',
    'todo_update_task' => 'todo_update',
    'submit_schedule' || 'query_schedules' || 'manage_schedule' => 'schedule',
    'update_memory' ||
    'update_project_memory' ||
    'update_chat_memory' => 'memory_update',
    'recall_project_memory' ||
    'search_project_memory' ||
    'search_chat_memory' ||
    'read_chat_memory' => 'memory',
    'conversation_search' ||
    'conversation_review' ||
    'search_chat_history' ||
    'read_chat_history' => 'conversation',
    'create_sub_agent' => 'sub_agent',
    'terminate_sub_agent' ||
    'get_sub_agent_status' ||
    'send_message_to_sub_agent' ||
    'stop_sub_agent' ||
    'answer_sub_agent_question' => 'agent',
    'git_review_changes' => 'git',
    'git_review_diff' => 'git_diff',
    'enter_worktree' => 'worktree_enter',
    'exit_worktree' => 'worktree_exit',
    'sleep' => 'wait',
    'ask_user' => 'ask',
    'submit_plan' => 'plan',
    'create_skill' => 'skill',
    'manage_personalization' => 'settings',
    'trigger_easter_egg' => 'easter_egg',
    _ => fallback != null && _order.contains(fallback) ? fallback : 'other',
  };
}

String toolGroupLabel(String kind, int n) {
  String times(String prefix) => n == 1 ? '$prefix once' : '$prefix $n times';
  String count(String verb, String noun) =>
      '$verb $n $noun${n == 1 ? '' : 's'}';
  return switch (kind) {
    'read' => local('读取 $n 个文件', count('Read', 'file')),
    'skill_read' => local('读取 $n 个技能', count('Read', 'skill')),
    'image' => local('查看 $n 份媒体', count('Viewed', 'media file')),
    'command' => local('执行 $n 条命令', count('Ran', 'command')),
    'write' => local('编辑 $n 个文件', count('Edited', 'file')),
    'search' => local('搜索 $n 次', times('Searched')),
    'web' => local('浏览 $n 个网页', count('Viewed', 'page')),
    'browser' => local('操作浏览器 $n 次', times('Used the browser')),
    'computer' => local('操作电脑 $n 次', times('Used the computer')),
    'remote_list' => local('查看远程工作区 $n 次', times('Listed remote workspaces')),
    'remote_switch' => local(
      '切换远程工作区 $n 次',
      times('Switched remote workspaces'),
    ),
    'tool_load' => local('加载工具 $n 次', times('Loaded tools')),
    'mcp' => local('调用 MCP 工具 $n 次', times('Used MCP tools')),
    'workflow_activate' => local('启动 $n 个工作流', count('Started', 'workflow')),
    'workflow_advance' => local('推进工作流 $n 次', times('Advanced workflows')),
    'workflow' => local('管理工作流 $n 次', times('Managed workflows')),
    'todo_create' => local('创建待办 $n 次', times('Created to-dos')),
    'todo_update' => local('更新待办 $n 次', times('Updated to-dos')),
    'schedule' => local('管理定时任务 $n 次', times('Managed schedules')),
    'memory_update' => local('更新记忆 $n 次', times('Updated memory')),
    'memory' => local('查看记忆 $n 次', times('Read memory')),
    'conversation' => local('回顾对话 $n 次', times('Reviewed conversations')),
    'sub_agent' => local('启动 $n 个子智能体', count('Started', 'agent')),
    'agent' => local('协调子智能体 $n 次', times('Coordinated agents')),
    'git' => local('检查 Git 变更 $n 次', times('Reviewed Git changes')),
    'git_diff' => local('查看 Git 差异 $n 次', times('Checked Git diffs')),
    'worktree_enter' => local('进入工作树 $n 次', times('Entered worktrees')),
    'worktree_exit' => local('退出工作树 $n 次', times('Left worktrees')),
    'wait' => local('等待 $n 次', times('Waited')),
    'ask' => local('提问 $n 次', times('Asked questions')),
    'plan' => local('提交 $n 份计划', count('Submitted', 'plan')),
    'skill' => local('创建 $n 个技能', count('Created', 'skill')),
    'settings' => local('更新设置 $n 次', times('Updated settings')),
    'easter_egg' => local('触发彩蛋 $n 次', times('Found Easter eggs')),
    'list' => local(
      '查看 $n 个目录',
      n == 1 ? 'Listed 1 directory' : 'Listed $n directories',
    ),
    _ => local('调用工具 $n 次', times('Used tools')),
  };
}
