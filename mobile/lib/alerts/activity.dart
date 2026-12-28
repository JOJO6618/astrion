import 'dart:convert';
import 'package:crypto/crypto.dart';

import '../data/entities.dart';

String _key(List<Object?> values) =>
    sha256.convert(utf8.encode(jsonEncode(values))).toString();

/// A notification tap is an opaque reference, not a workspace or command from
/// an untrusted Android launch intent. Resolve it against the current account.
String alertRoute(String scope, ThreadInfo info) =>
    _key([scope, info.lane.name, info.workspaceId, info.id]);

class ActivityNotice {
  const ActivityNotice(this.route, this.id, this.kind, this.thread);
  final String route, id, kind;
  final ThreadInfo thread;

  // The display title is deliberately outside the checkpoint and tap identity.
  Map<String, String> toPayload(bool zh) {
    final title = thread.title.trim().replaceAll(RegExp(r'\s+'), ' ');
    return {
      'id': id,
      'route': route,
      'title': title.isEmpty ? 'Astrion Remote' : title,
      'body': body(zh),
    };
  }

  String body(bool zh) => switch (kind) {
    'approval' => zh ? '有操作等待你批准' : 'An action needs your approval',
    'plan' => zh ? '有计划等待你审核' : 'A plan needs your review',
    'question' => zh ? '有问题等待你回答' : 'A question needs your answer',
    'failed' => zh ? '任务失败，点按查看详情' : 'Task failed. Tap to review.',
    _ => zh ? '任务已完成' : 'Your task is complete',
  };
}

class ActivityScan {
  const ActivityScan(
    this.checkpoint,
    this.notices,
    this.running,
    this.confirming,
  );
  final String checkpoint;
  final List<ActivityNotice> notices;
  final bool running, confirming;
}

/// Only opaque hashes and state flags go into native preferences. Foreground
/// activity seeds the previous sample and never causes a local notification.
ActivityScan scanActivity(
  String scope,
  List<TaskInfo> tasks, {
  String? previous,
}) {
  final baseline = previous == null || previous.isEmpty || previous == '{}';
  final old = baseline ? const {} : jsonDecode(previous) as Map;
  final next = <String, Object>{};
  final notices = <ActivityNotice>[];
  var running = false, confirming = false;
  for (final task in tasks) {
    if (task.id.isEmpty ||
        task.conversationId.isEmpty ||
        task.lane == Lane.asta) {
      continue;
    }
    final route = alertRoute(scope, task.thread);
    final run = _key([route, task.id]);
    final prior = old[route] as Map?;
    final same = prior?['run'] == run;
    final entry = <String, Object>{'run': run};
    next[route] = entry;
    running |= task.running;
    for (final (kind, ids) in [
      ('approval', task.approvals),
      ('plan', task.plans),
      ('question', task.questions),
    ]) {
      final seen = <String>{
        if (same) ...?(prior?[kind] as List?)?.cast<String>(),
      };
      final incoming = ids
          .where((id) => id.isNotEmpty)
          .map((id) => _key([run, kind, id]))
          .toSet()
          .difference(seen);
      if (!baseline && incoming.isNotEmpty) {
        notices.add(
          ActivityNotice(
            route,
            _key([run, kind, ...(incoming.toList()..sort())]),
            kind,
            task.thread,
          ),
        );
      }
      if (seen.isNotEmpty || incoming.isNotEmpty) {
        entry[kind] = [...seen, ...incoming];
      }
    }
    final terminal = task.status == 'succeeded' || task.status == 'failed';
    if (!terminal ||
        task.running ||
        task.waiting ||
        task.approvals.isNotEmpty ||
        task.plans.isNotEmpty ||
        task.questions.isNotEmpty) {
      continue;
    }
    if (baseline || same && prior?['done'] == true) {
      entry['done'] = true;
      continue;
    }
    // A foreground run can hand off to background work. Observe idle twice.
    if (!same || prior?['idle'] != task.status) {
      entry['idle'] = task.status;
      confirming = true;
      continue;
    }
    entry['done'] = true;
    notices.add(
      ActivityNotice(route, _key([run, task.status]), task.status, task.thread),
    );
  }
  return ActivityScan(jsonEncode(next), notices, running, confirming);
}
