part of 'transcript.dart';

/// One generation of a lazy list. The delegate reads the latest row even when
/// it first enters the viewport long after the last change. Listeners are only
/// allocated for rows actually built by the sliver.
class _TranscriptRows {
  _TranscriptRows(this.rows, this.replies, this.summary, this.waiting);
  List<ChatItem> rows;
  final Map<String, String> replies;
  final String? summary;
  final bool waiting;
  final _slots = <int, ValueNotifier<ChatItem>>{};

  ValueNotifier<ChatItem> at(int index) =>
      _slots.putIfAbsent(index, () => ValueNotifier(rows[index]));

  bool update(
    List<ChatItem> next,
    Map<String, String> answers,
    String? liveSummary,
    bool waitingForReply, {
    required bool groupByTime,
  }) {
    if (next.length != rows.length ||
        waiting != waitingForReply ||
        summary != liveSummary ||
        !mapEquals(replies, answers)) {
      return false;
    }
    // Neighbour spacing and keys depend on both role and identity. Let the
    // normal keyed list handle insertions, moves, grouping and completion.
    for (var i = 0; i < next.length; i++) {
      if (next[i].id != rows[i].id ||
          next[i].role != rows[i].role ||
          (groupByTime && next[i].time != rows[i].time)) {
        return false;
      }
    }
    rows = next;
    for (final slot in _slots.entries) {
      slot.value.value = next[slot.key];
    }
    return true;
  }
}
