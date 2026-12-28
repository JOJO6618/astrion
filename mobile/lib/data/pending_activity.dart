import '../network/remote.dart';
import 'entities.dart';
import 'wire.dart';

/// The activity index supplies human tool approvals. The interaction APIs
/// scope questions and plans to a Host workspace. Only ids enter the index or
/// a notification. The conversation snapshot still owns the actual decision.
Future<List<TaskInfo>> taskActivity(
  Remote remote,
  Object? data, {
  String? visibleTask,
  List<PendingAction> visibleActions = const [],
  bool Function()? current,
}) async {
  final entries = rows(data).toList(growable: false);
  final tasks = entries.map(parseTask).toList(growable: false);
  final groups = <String, List<int>>{};
  for (final (index, task) in tasks.indexed) {
    final workspace = task.workspaceId;
    if (workspace == null ||
        task.lane != Lane.agent ||
        task.id.isEmpty ||
        task.conversationId.isEmpty ||
        !task.running ||
        task.status == 'cancel_requested') {
      continue;
    }
    if (visibleTask != task.id) (groups[workspace] ??= []).add(index);
  }
  final found = <int, Map<String, Set<String>>>{};
  void add(int index, String kind, String id) {
    if (id.isNotEmpty) ((found[index] ??= {})[kind] ??= {}).add(id);
  }

  if (visibleTask != null) {
    for (final action in visibleActions) {
      if (action.kind != 'question' && action.kind != 'plan') continue;
      final index = tasks.indexWhere(
        (t) =>
            t.running &&
            t.id == visibleTask &&
            t.workspaceId == action.workspaceId &&
            t.id == action.taskId,
      );
      if (index >= 0) add(index, action.kind, action.id);
    }
  }
  Future<void> collect(String workspace, List<int> indices, String kind) async {
    final question = kind == 'question';
    final url = question
        ? '/api/user-questions/pending'
        : '/api/plan-approvals/pending';
    try {
      final reply = await remote.get(url, workspace: workspace);
      if (reply['success'] != true) return;
      for (final item in rows(reply['items'])) {
        if (item['status'] != 'pending' ||
            (item['workspace_id'] != null &&
                item['workspace_id'] != workspace)) {
          continue;
        }
        for (final index in indices) {
          final t = tasks[index];
          if (t.id == item['task_id'] &&
              t.conversationId == threadId(item['conversation_id'])) {
            add(
              index,
              kind,
              str(item[question ? 'question_id' : 'approval_id']),
            );
          }
        }
      }
    } on RemoteError {
      // Retain the Host's activity results even if one optional lookup fails.
    }
  }

  // At most two requests at once, independent of the number of conversations.
  for (final entry in groups.entries) {
    if (current?.call() == false) break;
    await Future.wait([
      for (final kind in ['question', 'plan'])
        collect(entry.key, entry.value, kind),
    ]);
  }
  for (final e in found.entries) {
    final raw = entries[e.key];
    final pending = row(raw['pending']);
    tasks[e.key] = parseTask({
      ...raw,
      'pending': {
        ...pending,
        for (final ids in e.value.entries)
          ids.key: {...strings(pending[ids.key]), ...ids.value}.toList(),
      },
    });
  }
  return tasks;
}
