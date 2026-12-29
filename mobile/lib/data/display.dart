import 'entities.dart';
import 'tool_groups.dart';
import 'wire.dart';

export 'tool_groups.dart' show groupTools, toolGroupLabel;

const compactModes = {'full', 'brief', 'hidden', 'hide_all'};

/// UI projection only. Neither the document tree nor its cursor are rewritten.
/// Never use this layer to decide whether a task is running or who owns it.
class MessageProjection {
  Object? _stamp;
  List<ChatItem> _last = const [];
  // Only the current projection's immutable segments are retained. An edit,
  // branch change or a different display mode invalidates the affected rows.
  Map<ChatItem, _ProjectedTurn> _turns = {};
  Object? _options;
  // As in ChatArea.assistantRounds, a hidden trigger still owns a footer.
  Map<String, String> replies = const {};
  String? liveSummary;

  List<ChatItem> build(
    List<ChatItem> source, {
    required Lane lane,
    bool active = false,
    bool foldWork = true,
    String compact = 'hide_all',
    bool preview = false,
    bool previewProgress = false,
  }) {
    // Preview rows already include their grouping and any live captions.
    // They have no server identities, so grouping adjacent blocks again
    // could turn a multi-part final answer into a spurious work summary.
    if (lane == Lane.asta ||
        source.isEmpty ||
        source.first.source == 'preview' &&
            source.every(
              (m) =>
                  m.source == 'preview' &&
                  m.id.startsWith('cached:') &&
                  m.messageId == null,
            )) {
      _stamp = null;
      _last = const [];
      _turns = {};
      replies = {};
      liveSummary = null;
      if (source.isEmpty || lane == Lane.asta) return source;
      final rows = <ChatItem>[];
      final blocks = <String>[];
      for (final item in source) {
        if (item is PreviewAnswer) {
          if (foldWork && item.workBefore) {
            rows.add(
              ChatItem(
                id: 'work:${item.id}',
                role: 'work',
                source: 'preview',
                text: '',
                elapsed: item.elapsed,
                interrupted: item.interrupted,
                label: _elapsedLabel(
                  item.elapsed,
                  interrupted: item.interrupted,
                ),
              ),
            );
          }
          blocks.add(item.text);
          if (item.endsReply) {
            replies[item.id] = blocks.join('\n\n');
            blocks.clear();
          }
        } else {
          blocks.clear();
        }
        rows.add(item);
      }
      return rows;
    }
    final stamp = (
      source,
      source.length,
      source.last,
      lane,
      active,
      foldWork,
      preview,
      previewProgress,
      compact,
      conversationLanguage,
    );
    if (stamp == _stamp) return _last;
    final display = <ChatItem>[];
    final options = (lane, foldWork, preview, compact, conversationLanguage);
    final previous = _options == options
        ? _turns
        : const <ChatItem, _ProjectedTurn>{};
    final priorGroups = <String, ChatItem>{
      if (_options == options)
        for (final item in _last)
          if (item.role == 'toolGroup') item.id: item,
    };
    _options = options;
    _turns = {};
    replies = {};
    liveSummary = null;
    final mode = compactModes.contains(compact) ? compact : 'hide_all';
    final turn = <ChatItem>[];
    ChatItem? anchor;
    void finish({bool live = false}) {
      if (turn.isEmpty) return;
      final start = anchor;
      final cached = previous[start];
      if (start != null &&
          !live &&
          cached != null &&
          sameWire(turn, cached.source)) {
        display.addAll(cached.rows);
        replies.addAll(cached.replies);
        _turns[start] = cached;
        turn.clear();
        return;
      }
      final answers = <String, String>{};
      final visible = _turn(
        whole: turn,
        anchor: start,
        active: live,
        fold: foldWork,
        preview: preview && !(live && previewProgress),
        replies: answers,
      );
      replies.addAll(answers);
      if (!live && !preview && start != null) {
        _turns[start] = _ProjectedTurn(List.of(turn), visible, answers);
      }
      if (live && !preview) {
        for (final (i, item) in visible.indexed) {
          final old = priorGroups[item.id];
          if (item.role == 'toolGroup' &&
              old != null &&
              sameWire(old.children, item.children)) {
            visible[i] = old;
          }
        }
        // As in MinimalBlocks, a finished tool is still the current caption
        // while waiting for actual output, even after a failed call.
        for (final item in visible.reversed) {
          if (item.role == 'assistant' && item.text.trim().isNotEmpty) break;
          if (item.category == 'compression' || item.role == 'work') break;
          if (const {'tool', 'toolGroup', 'thinking'}.contains(item.role)) {
            liveSummary = item.id;
            break;
          }
        }
      }
      display.addAll(visible);
      turn.clear();
    }

    for (final m in source) {
      // Keep the entire input batch outside both folds. Only its final
      // message owns the next reply and timer, including in cached previews.
      if (m.category == 'guidanceLeadIn' && !m.startsWork) {
        finish();
        anchor = null;
        display.add(m);
        continue;
      }
      // A manual compaction can run after the last user turn has finished.
      // Keep that turn folded while the standalone summary is still streaming.
      if (m.category == 'compression' &&
          m.streaming &&
          anchor?.elapsed != null) {
        finish();
        anchor = null;
      }
      // Keep an automatic work boundary even when the notice itself is hidden.
      if (m.startsWork || (m.role == 'user' && m.source.isEmpty)) {
        finish();
        anchor = m;
      }
      if (m.role == 'notice') {
        if (mode == 'hide_all' || (mode == 'hidden' && !m.multiAgent)) continue;
        if (mode == 'brief' && m.category == 'compact') {
          turn.add(
            ChatItem(
              id: m.id,
              role: 'notice',
              text: m.label ?? '',
              label: m.label,
              category: m.category,
              source: m.source,
              time: m.time,
              multiAgent: m.multiAgent,
              startsWork: m.startsWork,
              messageId: m.messageId,
              elapsed: m.elapsed,
              interrupted: m.interrupted,
            ),
          );
          continue;
        }
      }
      if (m.role != 'boundary' && !emptyText(m)) turn.add(m);
    }
    finish(live: active);
    _stamp = stamp;
    _last = display;
    return display;
  }
}

class _ProjectedTurn {
  const _ProjectedTurn(this.source, this.rows, this.replies);
  final List<ChatItem> source, rows;
  final Map<String, String> replies;
}

List<ChatItem> _turn({
  required List<ChatItem> whole,
  required ChatItem? anchor,
  required bool active,
  required bool fold,
  required bool preview,
  required Map<String, String> replies,
}) {
  final timed = anchor?.elapsed != null;
  final incomplete = whole.any(
    (m) =>
        m.optimistic ||
        (m.streaming &&
            (!timed || m.role == 'assistant' || m.category == 'compression')),
  );
  if (!preview && (active || incomplete)) {
    return groupTools(whole);
  }

  // The final answer may contain several provider text blocks. Earlier
  // assistant messages or a comment followed by tools are part of the work.
  var end = whole.length;
  while (end > 0 &&
      (whole[end - 1].role == 'notice' ||
          whole[end - 1].role == 'system' ||
          whole[end - 1].category == 'compression')) {
    end--;
  }
  var answer = end;
  if (end > 0 && whole[end - 1].role == 'assistant') {
    final last = whole[end - 1];
    answer--;
    while (answer > 0 &&
        last.messageId != null &&
        whole[answer - 1].role == 'assistant' &&
        whole[answer - 1].messageId == last.messageId) {
      answer--;
    }
  }

  final begin = whole.first.id == anchor?.id ? 1 : 0;
  final interrupted =
      (end > 0 && whole[end - 1].interrupted) || anchor?.interrupted == true;
  final elapsed =
      anchor?.elapsed ??
      _difference(anchor?.time, whole[end > 0 ? end - 1 : 0].time);
  final showWork =
      answer > begin || end < whole.length || (timed && answer < end);
  if (preview) {
    // The first and last answer blocks carry the time row and footer. A
    // hidden wake-up can start a new reply with no visible user message.
    return [
      if (begin == 1 && anchor?.role == 'user') whole.first,
      if (!incomplete)
        for (int i = answer; i < end; i++)
          PreviewAnswer(
            id: whole[i].id,
            text: whole[i].text,
            time: whole[i].time,
            files: whole[i].files,
            endsReply: i == end - 1,
            workBefore: showWork && i == answer,
            elapsed: i == answer ? elapsed : null,
            interrupted: interrupted,
          ),
    ];
  }
  if (answer < end) {
    replies[whole[end - 1].id] = whole
        .getRange(answer, end)
        .map((m) => m.text)
        .join('\n\n');
  }
  if (!fold) return groupTools(whole);
  final stopped = interrupted || answer == end;
  if (answer == end && !interrupted && anchor?.elapsed == null) {
    return groupTools(whole);
  }
  final display = <ChatItem>[];
  if (begin == 1) display.add(whole.first);
  final work = [
    for (int i = begin; i < whole.length; i++)
      if (i < answer || i >= end) whole[i],
  ];
  if (showWork) {
    final child = groupTools(work);
    display.add(
      ChatItem(
        id: 'work:${anchor?.id ?? child.first.id}',
        role: 'work',
        text: '',
        elapsed: elapsed,
        interrupted: stopped,
        failed: stopped,
        label: _elapsedLabel(elapsed, interrupted: stopped),
        children: child,
      ),
    );
  }
  if (answer < end) display.addAll(whole.sublist(answer, end));
  return display;
}

Duration? _difference(DateTime? start, DateTime? finish) {
  if (start == null || finish == null || finish.isBefore(start)) return null;
  return finish.difference(start);
}

String _elapsedLabel(Duration? duration, {required bool interrupted}) {
  if (duration == null) {
    return interrupted
        ? local('已中断', 'Interrupted')
        : local('工作过程', 'Work details');
  }
  final h = duration.inHours,
      m = duration.inMinutes % 60,
      s = duration.inSeconds % 60;
  final zh = [
    if (h > 0) '$h 小时',
    if (m > 0) '$m 分钟',
    if (s > 0) '$s 秒',
    if (duration.inSeconds == 0) '不到 1 秒',
  ].join(' ');
  final en = [
    if (h > 0) '${h}h',
    if (m > 0) '${m}m',
    if (s > 0) '${s}s',
    if (duration.inSeconds == 0) '<1s',
  ].join(' ');
  return interrupted
      ? local('已中断，用时 $zh', 'Interrupted after $en')
      : local('用时 $zh', 'Worked for $en');
}

/// Bound the work on each live save. LocalViews keeps at most 100 candidate
/// rows and strips tool payloads and server identities before storage.
List<ChatItem> previewItems(
  List<ChatItem> source, {
  required bool active,
  bool includeProgress = false,
}) {
  final live = active && includeProgress;
  return MessageProjection().build(
    live && source.length > 100 ? source.sublist(source.length - 100) : source,
    lane: Lane.agent,
    active: active,
    preview: true,
    previewProgress: live,
  );
}
