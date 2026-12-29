part of 'conversations.dart';

const _batchSize = 30;

/// Each registered workspace owns a full list independent of the selected
/// thread. Search results have a separate lifetime and never enter the cache.
class _Section {
  _Section(this.workspace);
  final String? workspace;
  Lane get lane => workspace == null ? Lane.chat : Lane.agent;
  String get route => '${lane.name}:${workspace ?? ''}';
  int request = 0, mutations = 0;
  int shown = _batchSize;
  int searchShown = _batchSize;
  bool seeded = false,
      ready = false,
      cached = false,
      loading = false,
      more = false;
  List<ThreadInfo> list = const [];
  List<ThreadInfo>? results;
  String? error;
}

class _SidebarUpdates {
  bool transitioning = false, pendingChange = false, changeQueued = false;
}

/// Defer sidebar-only notifications while its already-presented rows are moving.
/// Other conversation and task notifications continue normally.
void setSidebarTransition(Conversations conversations, bool transitioning) {
  conversations._setSidebarTransition(transitioning);
}

extension _Sidebar on Conversations {
  void _setSidebarTransition(bool transitioning) {
    if (_disposed) return;
    final root = _sidebarUpdates;
    if (root.transitioning == transitioning) return;
    root.transitioning = transitioning;
    if (!transitioning && root.pendingChange) _sidebarChanged();
  }

  void _sidebarChanged() {
    if (_disposed) return;
    final root = _sidebarUpdates;
    root.pendingChange = true;
    if (root.transitioning || root.changeQueued) return;
    root.changeQueued = true;
    scheduleMicrotask(() {
      root.changeQueued = false;
      if (_disposed || root.transitioning) return;
      root.pendingChange = false;
      _changed();
    });
  }

  bool _validRoute(ThreadInfo thread) {
    if (thread.id.trim().isEmpty || thread.id.contains('/')) return false;
    return switch (thread.lane) {
      Lane.chat => thread.workspaceId == null,
      Lane.asta => thread.workspaceId == null,
      Lane.agent =>
        thread.workspaceId?.isNotEmpty == true &&
            (workspaces.any((w) => w.id == thread.workspaceId) ||
                tasks.any(
                  (t) =>
                      t.lane == thread.lane &&
                      t.workspaceId == thread.workspaceId &&
                      t.conversationId == thread.id,
                )),
    };
  }

  _Section _section(String? ws) => _sidebar.putIfAbsent(ws, () => _Section(ws));
  bool _known(String? ws) => ws == null || workspaces.any((w) => w.id == ws);
  bool _live(_Section section, int request, int revision) =>
      !_disposed &&
      _sidebar[section.workspace] == section &&
      section.request == request &&
      revision == _sidebarRevision;

  List<ThreadInfo> _sectionRows(_Section section, List<ThreadInfo> base) {
    final q = _sidebarQuery.toLowerCase();
    if (q.isEmpty) return base;
    return section.results ??
        base
            .where(
              (t) =>
                  t.title.toLowerCase().contains(q) ||
                  t.preview.toLowerCase().contains(q),
            )
            .toList();
  }

  List<HistorySection> _sections() {
    final active = <String?, Set<String>>{};
    for (final t in tasks) {
      if (t.running && t.lane != Lane.asta) {
        (active[t.workspaceId] ??= <String>{}).add(t.conversationId);
      }
    }
    final query = _sidebarQuery.toLowerCase();
    final pinned = _pinnedRows()
        .where(
          (t) =>
              query.isEmpty ||
              !showChat &&
                  t.lane == Lane.chat &&
                  t.title.toLowerCase().contains(query),
        )
        .toList();
    final promoted = {for (final t in pinned) (t.workspaceId, t.id)};
    HistorySection view(Workspace? workspace) {
      final ws = workspace?.id;
      final section = _section(ws);
      final onPage = lane == section.lane && (ws == null || ws == workspaceId);
      final base = section.list.isEmpty && !section.ready && onPage
          ? history
          : section.list;
      final q = _sidebarQuery.toLowerCase();
      final found = _sectionRows(section, base);
      final all = promoted.isEmpty
          ? found
          : found.where((t) => !promoted.contains((ws, t.id))).toList();
      final shown = q.isEmpty ? section.shown : section.searchShown;
      final visible = all.take(shown).map((item) {
        final running = active[ws]?.contains(item.id) == true;
        final unread =
            !running &&
            _completions.unread('${section.route}:${item.id}') != null;
        return item.running == running && item.unread == unread
            ? item
            : _copyThread(item, running: running, unread: unread);
      }).toList();
      return HistorySection(
        key: section.route,
        lane: section.lane,
        title: workspace?.name ?? 'Chat',
        workspaceId: ws,
        threads: visible,
        loading: section.loading || onPage && loadingMore && q.isEmpty,
        hasMore:
            all.length > visible.length ||
            (q.isEmpty && section.more && !offline),
        cached:
            section.results == null &&
            (section.cached ||
                !section.ready && onPage && historyCached ||
                offline && base.isNotEmpty),
        error: section.error,
      );
    }

    return [
      if (pinned.isNotEmpty)
        HistorySection(
          key: 'pinned',
          title: local('置顶', 'Pinned'),
          lane: Lane.agent,
          threads: pinned,
        ),
      if (showChat) view(null),
      for (final w in workspaces) view(w),
    ];
  }

  void _updateSections() {
    _sidebar.removeWhere((ws, s) => !_known(ws));
    if (!_sidebarRequested || offline) return;
    final unseen = workspaces
        .map((ws) => _section(ws.id))
        .where((section) => !section.seeded && !section.loading)
        .map((section) => section.workspace)
        .toList();
    if (unseen.isNotEmpty) unawaited(_readMany(unseen, _sidebarRevision));
  }

  Future<void> _seedSection(_Section section) async {
    if (section.seeded || section.ready) return;
    section.seeded = true;
    final sequence = section.mutations;
    final entries = await _local.history(
      section.route,
      section.lane,
      section.workspace,
    );
    if (_disposed ||
        sequence != section.mutations ||
        _sidebar[section.workspace] != section ||
        section.ready ||
        entries.isEmpty) {
      return;
    }
    section.list = entries;
    section.cached = true;
    _sidebarChanged();
  }

  void _setSidebarQuery(String input) {
    final q = input.trim();
    if (q == _sidebarQuery) return;
    _resetQuery(q);
    _changed();
    _searchDelay = Timer(const Duration(milliseconds: 240), () {
      if (!_disposed && _sidebarQuery == q) unawaited(_refreshSidebar(q));
    });
  }

  void _resetQuery(String q) {
    _searchDelay?.cancel();
    _sidebarRevision++;
    _sidebarQuery = q;
    for (final section in _sidebar.values) {
      section.results = null;
      section.error = null;
      section.loading = false;
      section.searchShown = _batchSize;
    }
  }

  Future<void> _refreshSidebar(String raw) async {
    if (_disposed) return;
    _sidebarRequested = true;
    final query = raw.trim();
    _searchDelay?.cancel();
    if (query != _sidebarQuery) _resetQuery(query);
    final revision = _sidebarRevision;
    final agents = workspaces.map((w) => w.id).toList();
    final ids = <String?>[if (showChat) null, ...agents];
    if (query.isEmpty) unawaited(_refreshPins());
    // The foreground thread already owns the reconnect timer. Opening or
    // typing in the drawer must not start a TLS handshake for every workspace.
    if (offline) {
      await Future.wait([for (final ws in ids) _seedSection(_section(ws))]);
      return;
    }
    for (final ws in ids) {
      unawaited(_seedSection(_section(ws)));
    }
    _sidebarChanged();
    if (query.isNotEmpty && agents.isNotEmpty) {
      await Future.wait([
        if (showChat) _readSection(null),
        _queryAgents(agents),
      ]);
      return;
    }
    await _readMany(ids, revision);
  }

  Future<void> _readMany(List<String?> ids, int revision) async {
    // Leave transport capacity for message polling and optimistic sends.
    var next = 0;
    Future<void> worker() async {
      while (next < ids.length &&
          !_disposed &&
          !offline &&
          revision == _sidebarRevision) {
        final ws = ids[next++];
        await _readSection(ws);
      }
    }

    await Future.wait([for (int i = 0; i < 3 && i < ids.length; i++) worker()]);
  }

  Future<void> _queryAgents(List<String> ids) async {
    final revision = _sidebarRevision;
    final owners = <_Section, int>{};
    for (final id in ids) {
      final bucket = _section(id);
      bucket.loading = true;
      bucket.error = null;
      owners[bucket] = ++bucket.request;
    }
    _sidebarChanged();
    try {
      final q = Uri.encodeQueryComponent(_sidebarQuery);
      final response = await remote.get(
        '/api/conversations/search?q=$q&limit=50&all_workspaces=1',
        workspace: ids.first,
      );
      final groups = row(response['data'])['groups'];
      if (groups is! List) throw const FormatException('Missing groups');
      final results = <String, Row>{
        for (final group in rows(groups)) str(group['workspace_id']): group,
      };
      for (final entry in owners.entries) {
        final bucket = entry.key;
        if (!_live(bucket, entry.value, revision)) continue;
        bucket.results = _batch(bucket, results[bucket.workspace]?['results']);
      }
    } catch (e) {
      for (final entry in owners.entries) {
        if (_live(entry.key, entry.value, revision)) {
          entry.key.error = _sectionError(e);
        }
      }
    } finally {
      for (final entry in owners.entries) {
        if (_live(entry.key, entry.value, revision)) entry.key.loading = false;
      }
      _sidebarChanged();
    }
  }

  String _sectionError(Object e) =>
      e is RemoteError ? e.message : local('暂时无法加载', 'Could not load');

  List<ThreadInfo> _batch(_Section section, Object? raw) {
    final page = _View(section.lane, section.workspace, null);
    final batch = <String, ThreadInfo>{};
    for (final item in rows(raw)) {
      if (optional(item['workspace_id']) != null &&
          item['workspace_id'] != section.workspace) {
        continue;
      }
      final thread = _thread(page, item);
      if (thread.id.isNotEmpty) batch[thread.id] = thread;
    }
    return batch.values.toList();
  }

  Future<void> _readSection(String? ws, {bool more = false}) async {
    if (_disposed || !_known(ws) || ws == null && !showChat) return;
    final section = _section(ws);
    unawaited(_seedSection(section));
    final q = _sidebarQuery;
    final searching = q.isNotEmpty;
    if (more) {
      if (section.loading) return;
      final source = _sectionRows(section, section.list);
      if ((searching ? section.searchShown : section.shown) < source.length) {
        if (searching) {
          section.searchShown += _batchSize;
        } else {
          section.shown += _batchSize;
        }
        _sidebarChanged();
        return;
      }
      if (searching || !section.more || ws == null || offline) return;
    }
    final owner = ++section.request;
    final revision = _sidebarRevision;
    section.error = null;
    section.loading = true;
    _sidebarChanged();
    try {
      final query = Uri.encodeQueryComponent(q);
      final offset = more ? section.list.length : 0;
      final limit = more
          ? _batchSize
          : section.list.length.clamp(_batchSize, 10000);
      final path = ws == null
          ? '/api/chat/conversations${searching ? '?q=$query' : ''}'
          : searching
          ? '/api/conversations/search?q=$query&limit=50'
          : '/api/conversations?limit=$limit&offset=$offset&non_empty=1';
      final response = await remote.get(path, workspace: ws);
      if (!_live(section, owner, revision)) return;
      final data = response['data'];
      final raw = ws == null
          ? data
          : row(data)[searching ? 'results' : 'conversations'];
      if (raw is! List) throw const FormatException('Missing threads');
      final batch = _batch(section, raw);
      if (searching) {
        section.results = batch;
      } else {
        final items = <String, ThreadInfo>{
          if (more)
            for (final t in section.list) t.id: t,
          for (final t in batch) t.id: t,
        };
        section.list = items.values.toList();
        section.more =
            row(data)['has_more'] == true &&
            batch.isNotEmpty &&
            section.list.length > offset;
        if (more) section.shown += _batchSize;
        section.ready = true;
        section.cached = false;
        _rememberPinTitles(section.list);
        _local.rememberHistory(section.route, section.list);
      }
    } catch (e) {
      if (_live(section, owner, revision)) section.error = _sectionError(e);
    } finally {
      if (_live(section, owner, revision)) {
        section.loading = false;
        _sidebarChanged();
      }
    }
  }

  void _publishHistory(_View page) {
    final section = _section(page.workspace);
    // Never shrink an independently paged workspace on a first-page refresh.
    if (section.ready && _more && section.list.length > _history.length) {
      section.list = {
        for (final item in _history) item.id: item,
        for (final item in section.list.skip(_history.length)) item.id: item,
      }.values.toList();
    } else {
      section.list = _history;
      section.more = _more;
    }
    section.ready = true;
    section.cached = false;
    section.seeded = true;
    if (_sidebarQuery.isEmpty) {
      section.request++;
      section.loading = false;
      section.error = null;
    }
    _rememberPinTitles(section.list);
    _local.rememberHistory(page.route, section.list);
  }

  ThreadInfo _copyThread(
    ThreadInfo t, {
    String? title,
    bool? running,
    bool? unread,
  }) => ThreadInfo(
    id: t.id,
    title: title ?? t.title,
    lane: t.lane,
    workspaceId: t.workspaceId,
    preview: t.preview,
    updatedAt: t.updatedAt,
    running: running ?? t.running,
    unread: unread ?? t.unread,
  );

  void _mutateThread(ThreadInfo item, {String? title}) {
    final bucket = _section(item.workspaceId);
    if (isPinned(item)) {
      final key = (item.workspaceId, item.id);
      if (title == null) {
        _pins.titles.remove(key);
      } else {
        _pins.titles[key] = title;
      }
      _local.rememberPinned(_pinnedRows());
    }
    bucket.request++;
    bucket.mutations++;
    bucket.loading = false;
    List<ThreadInfo> apply(List<ThreadInfo> input) => [
      for (final thread in input)
        if (thread.id != item.id)
          thread
        else if (title != null)
          _copyThread(thread, title: title),
    ];
    bucket.list = apply(bucket.list);
    if (bucket.results != null) bucket.results = apply(bucket.results!);
    if (bucket.route == _page.route) {
      _historyRequest++;
      _historyBusy = false;
      _history = apply(_history);
    }
    if (bucket.ready || bucket.cached) {
      _local.rememberHistory(bucket.route, bucket.list);
    }
    _changed();
  }
}
