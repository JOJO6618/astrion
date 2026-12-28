import 'entities.dart';
import 'wire.dart';

/// One temporary row per active Asta turn. It never enters message history.
class AstaActivity {
  String? _task, _target;
  int _serial = 0;
  ChatItem? bubble;

  void clear() {
    _task = _target = null;
    bubble = null;
  }

  /// Reconcile with new messages before the timeline is mutated. A changes
  /// response can be newer than the state that caused us to fetch it.
  void receive({
    required String? task,
    required Row state,
    required Map<String, Row> timeline,
    required Iterable<Row> changes,
    required Map<String, String> aliases,
  }) {
    final current = row(state['activity']);
    final activity = current.isEmpty || current['state'] == 'wait'
        ? row(state['activity_hint'])
        : current;
    final target = optional(activity['message_id']);
    final after = optional(state['activity_after']);
    var delivered = target != null && timeline.containsKey(target);
    var overtaken = false;
    for (final message in changes) {
      final id = optional(message['id']);
      if (id == null || message['role'] != 'assistant') continue;
      if (id == target) delivered = true;
      if (timeline.containsKey(id)) continue;
      final owner = optional(message['task_id']);
      if (bubble != null &&
          (_target != null ? id == _target : owner == _task)) {
        if (optional(message['text']) != null) aliases[id] = bubble!.id;
        clear();
      }
      if (owner == task && task != null) {
        // With the new Host, distinguish a tool after a reply in the same
        // poll from a stale tool superseded by a newer reply.
        overtaken = id != after;
      }
    }
    if (_task != task) clear();
    if (task == null || delivered || overtaken) return;
    final label = _label(activity);
    if (label == null) return; // Wait and short gaps keep the previous label.
    _task = task;
    _target = target;
    if (bubble?.text == label) return;
    bubble = ChatItem(
      id: bubble?.id ?? 'asta-activity:$task:${++_serial}',
      role: 'assistant',
      source: 'astaActivity',
      text: label,
      time: bubble?.time ?? DateTime.now(),
    );
  }

  String? _label(Row activity) {
    final intent = optional(str(activity['intent']).trim());
    if (intent != null) return intent;
    switch (activity['state']) {
      case 'think':
        return local('正在思考…', 'Thinking…');
      case 'reply':
        return bubble?.text ?? local('正在回复…', 'Replying…');
      case 'tool':
        final tool = str(activity['tool']);
        if (tool == 'send_message_to_user') {
          return bubble?.text ?? local('正在回复…', 'Replying…');
        }
        return switch (activity['activity'] ?? tool) {
          'read' || 'read_file' => local('正在读取…', 'Reading…'),
          'write' || 'write_file' || 'edit_file' => local('正在写入…', 'Writing…'),
          'search' || 'web_search' => local('正在搜索…', 'Searching…'),
          'execute' || 'run_command' => local('正在执行命令…', 'Running a command…'),
          _ => local('正在调用工具…', 'Using a tool…'),
        };
      default:
        return null;
    }
  }
}
