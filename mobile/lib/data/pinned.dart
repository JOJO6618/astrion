part of 'conversations.dart';

typedef _Pin = (String?, String);

class _PinnedThreads {
  static const field = 'sidebar_pinned_conversations';
  List<_Pin> order = const [];
  final titles = <_Pin, String>{};
  int revision = 0;
  bool saving = false;

  static List<_Pin> parse(Iterable<Row> input) => <_Pin>{
    for (final raw in input)
      if (raw['workspace_id'] is String &&
          optional(raw['conversation_id']) != null &&
          !str(raw['conversation_id']).contains('/'))
        (optional(raw['workspace_id']), str(raw['conversation_id'])),
  }.take(100).toList();
}

extension SidebarPins on Conversations {
  bool isPinned(ThreadInfo item) =>
      _pins.order.contains((item.workspaceId, item.id));

  Future<void> _primeLists() async {
    final ticket = _pins.revision;
    final cached = await _local.pinned();
    if (!_disposed && _pins.revision == ticket && !_pins.saving) {
      _pins.order = _PinnedThreads.parse(cached);
      for (final pin in cached) {
        _pins.titles[(
          optional(pin['workspace_id']),
          str(pin['conversation_id']),
        )] = str(
          pin['title'],
        );
      }
      _sidebarChanged();
    }
    if (_disposed) return;
    if (showChat) await _seedSection(_section(null));
  }

  List<TaskInfo> get visibleTasks => showChat
      ? tasks
      : tasks.where((t) => t.lane != Lane.chat || isPinned(t.thread)).toList();

  void _primeWorkspaces() {
    for (final workspace in workspaces) {
      unawaited(_seedSection(_section(workspace.id)));
    }
  }

  Iterable<ThreadInfo> _pinnedRows() sync* {
    for (final key in _pins.order) {
      final title = _pins.titles[key];
      if (title == null || !_known(key.$1)) continue;
      final section = _section(key.$1);
      final running = tasks.any(
        (t) =>
            t.running &&
            t.lane == section.lane &&
            t.workspaceId == key.$1 &&
            t.conversationId == key.$2,
      );
      yield ThreadInfo(
        id: key.$2,
        title: title,
        lane: section.lane,
        workspaceId: key.$1,
        running: running,
        unread:
            !running &&
            _completions.unread('${section.route}:${key.$2}') != null,
      );
    }
  }

  void _rememberPinTitles(Iterable<ThreadInfo> items) {
    if (_pins.order.isEmpty) return;
    var changed = false;
    for (final t in items) {
      final key = (t.workspaceId, t.id);
      if (_pins.order.contains(key) && _pins.titles[key] != t.title) {
        _pins.titles[key] = t.title;
        changed = true;
      }
    }
    if (changed) _local.rememberPinned(_pinnedRows());
  }

  Future<List<_Pin>> _readPins() async {
    final prefs = row((await remote.get('/api/personalization'))['data']);
    if (prefs[_PinnedThreads.field] is! List) {
      throw const FormatException('Missing pins');
    }
    return _PinnedThreads.parse(rows(prefs[_PinnedThreads.field]));
  }

  Future<void> _refreshPins() async {
    if (_disposed || offline || _pins.saving) return;
    final ticket = ++_pins.revision;
    try {
      final order = await _readPins();
      if (_disposed || ticket != _pins.revision) return;
      await _applyPins(order, ticket);
    } catch (_) {
      // Keep the existing directory through temporary transport failures.
    }
  }

  Future<void> _applyPins(List<_Pin> order, int ticket) async {
    _pins.order = order;
    _pins.titles.removeWhere(
      (key, _) => !order.contains(key) || !_known(key.$1),
    );
    final missing = <_Pin>[];
    for (final key in order) {
      if (!_known(key.$1)) continue;
      final section = _section(key.$1);
      final item = section.list.where((t) => t.id == key.$2).firstOrNull;
      if (item != null && !_pins.titles.containsKey(key)) {
        _pins.titles[key] = item.title;
      }
      if (item == null || section.cached || (key.$1 == null && !showChat)) {
        missing.add(key);
      }
    }
    _local.rememberPinned(_pinnedRows());
    _sidebarChanged();
    // Never load a whole chat or its history list for a sidebar label.
    var next = 0;
    Future<void> resolve() async {
      while (next < missing.length && !_disposed && ticket == _pins.revision) {
        final key = missing[next++];
        final section = _section(key.$1);
        final mutations = section.mutations;
        final base = key.$1 == null
            ? '/api/chat/conversations'
            : '/api/conversations';
        try {
          final payload = await remote.get(
            '$base/${pathPart(key.$2)}/metadata',
            workspace: key.$1,
          );
          final data = row(payload['data']);
          if (_disposed || ticket != _pins.revision) return;
          if (_sidebar[key.$1] != section || mutations != section.mutations) {
            continue;
          }
          if (data['id'] != key.$2 ||
              optional(data['workspace_id']) != key.$1 ||
              data['title'] is! String) {
            continue;
          }
          _pins.titles[key] = str(data['title']);
        } on RemoteError catch (e) {
          if (_disposed || ticket != _pins.revision) return;
          if (_sidebar[key.$1] != section || mutations != section.mutations) {
            continue;
          }
          if (e.status == 403 || e.status == 404) _pins.titles.remove(key);
        } catch (_) {
          continue;
        }
        _sidebarChanged();
      }
    }

    await Future.wait([resolve(), resolve()]);
    if (!_disposed && ticket == _pins.revision) {
      _local.rememberPinned(_pinnedRows());
    }
  }

  Future<void> setPinned(ThreadInfo item, bool value) async {
    if (_pins.saving ||
        _disposed ||
        !_validRoute(item) ||
        item.lane == Lane.asta) {
      return;
    }
    final key = (item.workspaceId, item.id);
    _pins.saving = true;
    final ticket = ++_pins.revision;
    try {
      final latest = await _readPins();
      if (_disposed || ticket != _pins.revision || !_known(key.$1)) return;
      final order = [
        if (value) key,
        ...latest.where((entry) => entry != key),
      ].take(100).toList();
      final result = await remote.post('/api/personalization', {
        _PinnedThreads.field: [
          for (final p in order)
            {'workspace_id': p.$1 ?? '', 'conversation_id': p.$2},
        ],
      });
      if (_disposed || ticket != _pins.revision) return;
      if (result['success'] != true) {
        throw const FormatException('Pin update failed');
      }
      if (value) _pins.titles[key] = item.title;
      unawaited(_applyPins(order, ticket));
    } finally {
      _pins.saving = false;
    }
  }
}
