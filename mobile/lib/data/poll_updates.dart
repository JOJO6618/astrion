part of 'conversations.dart';

/// Only compare state consumed by the UI. Cursor movement and cache bookkeeping
/// still happen when the screen has nothing to repaint.
class _PollState {
  _PollState(Conversations c, _View page)
    : frame = (
        page.id,
        page.taskId,
        page.title,
        page.error,
        page.started,
        page.cached,
        page.offline,
        page.rebase,
        page.submission,
        page.stopping,
        page.automatedReview,
        page.items.isEmpty,
        page.controls.direct,
        page.controls.network,
        page.controls.used,
        page.controls.totals,
        page.controls.limit,
        page.controls.baseline,
        page.controls.compressing,
        c.astaEnabled,
      ),
      settings = page.settings,
      queued = page.controls.queued,
      pending = page.pending,
      body = (
        page.items,
        page.activity,
        page.astaActivity.bubble,
        c.waitingForFirstContent,
      );

  final Object frame, body;
  final Row settings, queued;
  final List<PendingAction> pending;

  bool samePage(_PollState other) {
    if (frame != other.frame ||
        !sameWire(settings, other.settings) ||
        !sameWire(queued, other.queued) ||
        pending.length != other.pending.length) {
      return false;
    }
    for (var i = 0; i < pending.length; i++) {
      final a = pending[i], b = other.pending[i];
      // The approval stamp deliberately excludes changing review progress.
      if (a.stamp != b.stamp ||
          a.kind != b.kind ||
          a.id != b.id ||
          a.taskId != b.taskId ||
          a.reviewProgress != b.reviewProgress) {
        return false;
      }
    }
    return true;
  }
}

bool _sameTasks(List<TaskInfo> old, List<TaskInfo> next) {
  if (old.length != next.length) return false;
  for (var i = 0; i < old.length; i++) {
    final a = old[i], b = next[i];
    if (a.id != b.id ||
        a.conversationId != b.conversationId ||
        a.workspaceId != b.workspaceId ||
        a.workspaceName != b.workspaceName ||
        a.lane != b.lane ||
        a.title != b.title ||
        a.status != b.status ||
        a.updatedAt != b.updatedAt ||
        a.error != b.error ||
        a.backgroundRunning != b.backgroundRunning ||
        a.waiting != b.waiting ||
        !listEquals(a.approvals, b.approvals) ||
        !listEquals(a.questions, b.questions) ||
        !listEquals(a.plans, b.plans)) {
      return false;
    }
  }
  return true;
}

extension _ProjectedView on _View {
  void mergeLive(List<ChatItem> blocks) {
    final merged = joinItems(committed, blocks);
    if (!listEquals(items, merged)) items = merged;
  }
}
