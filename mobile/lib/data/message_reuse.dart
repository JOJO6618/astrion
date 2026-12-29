part of 'messages.dart';

/// Owned by one opened view. HistoryRows preserves the decoded row objects of
/// unchanged messages. Weak keys let discarded branches and old snapshots go.
class MessageReuse {
  final _bodies =
      Expando<
        ({Object context, List<String> versions, List<ChatItem> items})
      >();
  final _calls = Expando<({Object context, ChatItem item})>();
  Map<Object, ({Row raw, ChatItem? item})> _live = {};

  List<ChatItem> _body(
    Row row,
    Object context,
    List<String> versions,
    List<ChatItem> Function() parse,
  ) {
    final old = _bodies[row];
    if (old != null &&
        old.context == context &&
        sameWire(old.versions, versions)) {
      return old.items;
    }
    final items = parse();
    _bodies[row] = (context: context, versions: versions, items: items);
    return items;
  }

  // A reply can arrive after the assistant's call has already been committed.
  // Cache each call separately so one parallel result only invalidates its pair.
  ChatItem _call(Row call, Object context, ChatItem Function() parse) {
    final old = _calls[call];
    if (old != null && old.context == context) return old.item;
    final item = parse();
    _calls[call] = (context: context, item: item);
    return item;
  }

  void clearLive() => _live = {};
}
