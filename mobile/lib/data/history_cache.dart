part of 'conversations.dart';

/// Scoped to one navigation, including repeat visits to the same conversation.
/// No task cursor, pending decision or permission is restored from disk.
class _HistoryState {
  DateTime opened = DateTime.now();
  Future<void>? read;
  HistoryRows? base;
  String stamp = '';
  Row chat = const {};
  Row _display = const {};
  int displayRevision = 0;
  Object? savedLive, preview;
  Row get display => _display;
  set display(Row value) {
    if (sameWire(value, _display)) return;
    _display = value;
    displayRevision++;
  }

  DateTime? lastWrite;
  bool dirty = false;
  bool filling = false;
  // Display only. Never assign a task id or resume a cursor from disk.
  bool cachedActive = false;
  String? seenTask;
  String? seenStatus;
  String get query => base?.query ?? 'v2';

  void capture(HistoryRows next, Row metadata, Row live) {
    final info = row(metadata['chat']);
    final nextChat = {
      for (final key in ['revision', 'latest_leaf_id', 'turns', 'summaries'])
        if (info.containsKey(key)) key: info[key],
    };
    if (stamp.isEmpty || !identical(base, next) || !sameWire(nextChat, chat)) {
      dirty = true;
      stamp = uuid();
    }
    base = next;
    chat = nextChat;
    final compression = row(row(live['state'])['compression']);
    display = {
      if (live['messages'] is List) 'messages': live['messages'],
      if (compression.isNotEmpty) 'state': {'compression': compression},
    };
  }
}

extension _HistoryCache on Conversations {
  void _startReading(_View page, {required bool runningHint}) {
    if (page.id == null || page.archive.read != null) return;
    // A tiny first paint stays independent of decompression of the complete
    // history. Only a complete authenticated file supplies a network base.
    unawaited(_previewThread(page, runningHint: runningHint));
    page.archive.read = _readFullHistory(page);
  }

  Future<void> _readFullHistory(_View page) async {
    final scope = page.scope;
    final saved = await _threads.read(scope, page.archive.opened);
    if (saved == null || !_owns(page) || page.started || page.scope != scope)
      return;
    try {
      final history = HistoryRows.stored(saved);
      final live = row(saved['live']);
      final display = row(live['display']);
      final meta = row(saved['chat']);
      final token = optional(saved['stamp']);
      if (token == null) return;
      if (page.lane == Lane.asta) {
        final revision = number(saved['revision'], -1);
        if (revision < 0 || saved['older'] == true && saved['before'] is! int)
          return;
        final timeline = {for (final m in history.messages) str(m['id']): m};
        if (timeline.containsKey('') ||
            timeline.length != history.messages.length)
          return;
        final ordered = timeline.values.toList()
          ..sort(
            (a, b) => number(a['sequence']).compareTo(number(b['sequence'])),
          );
        page.items = astaItems(ordered, <PendingAction>[], null);
        page.timeline.addAll(timeline);
        page.revision = revision;
        page.before = saved['before'] as int?;
        page.older = saved['older'] == true;
      } else {
        final tree = page.lane == Lane.chat
            ? ChatTree({
                'messages': history.messages,
                'metadata': {'chat': meta},
              })
            : null;
        final past = historyItems(
          history: tree?.path(null) ?? history.messages,
          lane: page.lane,
          workspace: page.workspace,
          conversation: page.id,
          aliases: {},
          tree: tree,
          active: live['active'] == true,
          reuse: page.reuse,
        );
        final current = liveItems(
          display,
          page.lane,
          page.workspace,
          reuse: page.reuse,
        );
        page.items = joinItems(past, current);
        page.committed = past;
        page.tree = tree;
      }
      page.archive
        ..cachedActive = live['active'] == true
        ..base = history
        ..stamp = token
        ..chat = meta
        ..display = display;
      if (page.title.isEmpty)
        page.title = str(live['title'], str(saved['title']));
      final key = optional(live['model'] ?? saved['model']);
      if (key != null && page.models.isEmpty) {
        page.models = [
          ModelChoice(key: key, name: str(live['model_name'], key)),
        ];
        page.settings = {'model_key': key};
      }
      page.cached = true;
      page.refreshing = page.loading || page.refreshing;
      page.loading = false;
      _changed();
    } catch (_) {
      // A malformed entry must never supply a cursor or leave a partial tree.
      page.archive.base = null;
      page.timeline.clear();
      _threads.forget(scope);
    }
  }

  void _saveHistory(_View page, {bool force = false}) {
    if (!_owns(page) || page.id == null || page.cached || !page.started) return;
    final archive = page.archive;
    final now = DateTime.now();
    if (!recentOpen(archive.opened, now)) return;
    final asta = page.lane == Lane.asta;
    if (!asta && archive.base == null) return;
    if (!force &&
        archive.lastWrite != null &&
        now.difference(archive.lastWrite!) <
            const Duration(milliseconds: 1100)) {
      return;
    }
    final key = optional(page.settings['model_key']);
    final active = page.taskId != null;
    final modelName = page.models.where((m) => m.key == key).firstOrNull?.name;
    final live = (
      archive.stamp,
      archive.opened,
      page.title,
      key,
      modelName,
      active,
      active ? archive.displayRevision : null,
    );
    // Force only bypasses throttling. Unchanged data needs no new write even
    // when leaving a conversation, losing focus or receiving a terminal event.
    if (!archive.dirty && (asta || archive.savedLive == live)) return;
    archive.lastWrite = now;
    if (archive.dirty || archive.stamp.isEmpty) {
      if (asta) archive.stamp = uuid();
      final stamp = archive.stamp;
      _threads.save(
        page.scope,
        archive.opened,
        {
          'stamp': stamp,
          'title': page.title,
          'model': key,
          if (asta) ...{
            'messages': page.timeline.values.toList(growable: false),
            'revision': page.revision,
            'before': page.before,
            'older': page.older,
          } else ...{
            'messages': archive.base!.messages,
            'version': archive.base!.version,
            if (archive.base!.hashes != null) 'hashes': archive.base!.hashes,
            if (page.lane == Lane.chat) 'chat': archive.chat,
          },
        },
        onFailure: () {
          if (_owns(page) && archive.stamp == stamp) archive.dirty = true;
        },
      );
      archive.dirty = false;
    }
    if (asta) return;
    // The small preview follows the same throttle and final flush as .live.
    if (active) _rememberPreview(page);
    archive.savedLive = live;
    _threads.save(
      page.scope,
      archive.opened,
      {
        'stamp': archive.stamp,
        'title': page.title,
        'model': key,
        'model_name': modelName,
        'active': active,
        'display': active ? archive.display : const <String, dynamic>{},
      },
      live: true,
      onFailure: () {
        if (_owns(page) && archive.savedLive == live) archive.savedLive = null;
      },
    );
  }

  void _forgetHistory(_View page) {
    _threads.forget(page.scope);
    _local.forget(page.route, page.scope);
    if (!_owns(page)) return;
    page.archive.base = null;
    page.archive.stamp = '';
    page.archive.display = const {};
    page.archive.savedLive = page.archive.preview = null;
    page.reuse = MessageReuse();
    page.committedContext = null;
    page.liveTools = const [];
    page.items = page.committed = const [];
    page.timeline.clear();
    if (page.lane == Lane.asta) {
      page.astaActivity.clear();
      page.aliases.clear();
    }
    page.tree = null;
    page.cached = false;
    page.started = false;
    page.taskId = null;
    page.pending = const [];
  }
}
