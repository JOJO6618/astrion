part of 'conversations.dart';

bool _activeTask(Object? status) =>
    const {'pending', 'running', 'cancel_requested'}.contains(status);

extension _Polling on Conversations {
  ThreadInfo _thread(_View page, Row raw) {
    final id = threadId(raw['id'] ?? raw['conversation_id']);
    return ThreadInfo(
      id: id,
      title: str(raw['title'], local('新对话', 'New chat')),
      lane: page.lane,
      workspaceId: page.workspace,
      updatedAt: instant(raw['updated_at'] ?? raw['created_at']),
      preview: str(
        raw['snippet'],
        str(raw['preview'], str(raw['first_message'])),
      ),
      running: _tasks.any(
        (t) =>
            t.workspaceId == page.workspace &&
            t.conversationId == id &&
            t.running,
      ),
    );
  }

  Future<void> _readHistory(bool more) async {
    final page = _page;
    if (_disposed ||
        page.lane == Lane.asta ||
        (page.lane == Lane.chat && !showChat) ||
        (page.lane == Lane.agent && page.workspace == null)) {
      return;
    }
    if (more && (!_more || _historyBusy)) return;
    final owner = ++_historyRequest;
    _historyBusy = true;
    _changed();
    try {
      final section = _section(page.workspace);
      final sidebarOwner = section.request;
      final offset = more ? _history.length : 0;
      // A new first row shifts all subsequent offsets. Fetch the expanded
      // prefix in one snapshot rather than splicing at an obsolete offset.
      final shown = section.list.length > _history.length
          ? section.list.length
          : _history.length;
      final limit = more ? 50 : shown.clamp(50, 10000);
      final result = page.lane == Lane.chat
          ? await remote.get('/api/chat/conversations')
          : await remote.get(
              '/api/conversations?limit=$limit&offset=$offset&non_empty=1',
              workspace: page.workspace,
            );
      if (!_owns(page) || owner != _historyRequest) return;
      final data = result['data'];
      final raw = page.lane == Lane.chat ? data : row(data)['conversations'];
      if (raw is! List) {
        throw FormatException(local('历史记录格式异常', 'Invalid conversation list'));
      }
      final incoming = rows(raw).where(
        (item) =>
            optional(item['workspace_id']) == null ||
            item['workspace_id'] == page.workspace,
      );
      final merged = {
        if (more)
          for (final h in _history) h.id: h,
      };
      for (final item in incoming) {
        final next = _thread(page, item);
        if (next.id.isNotEmpty) merged[next.id] = next;
      }
      _history = merged.values.toList();
      page.historyRead = true;
      _historyCached = false;
      _more = row(data)['has_more'] == true && incoming.isNotEmpty;
      if (section.request == sidebarOwner &&
          _sidebar[page.workspace] == section) {
        _publishHistory(page);
      }
      final title = _history.where((h) => h.id == page.id).firstOrNull?.title;
      if (title != null && page.title.isEmpty) page.title = title;
    } catch (e) {
      if (owner == _historyRequest) {
        _issue(page, e);
        if (page.offline) _planPoll(page);
      }
    } finally {
      if (_owns(page) && owner == _historyRequest) {
        _historyBusy = false;
        _changed();
      }
    }
  }

  Future<List<ThreadInfo>> _search(String query) async {
    if (query.isEmpty) return history;
    if (offline) return searchLocal(query);
    final page = _page;
    if (page.lane == Lane.asta ||
        (page.lane == Lane.chat && !showChat) ||
        (page.lane == Lane.agent && page.workspace == null)) {
      return [];
    }
    try {
      final q = Uri.encodeQueryComponent(query);
      final result = page.lane == Lane.chat
          ? await remote.get('/api/chat/conversations?q=$q')
          : await remote.get(
              '/api/conversations/search?q=$q&limit=100',
              workspace: page.workspace,
            );
      if (!_owns(page)) return [];
      final data = result['data'];
      return rows(
        page.lane == Lane.chat ? data : row(data)['results'],
      ).map((item) => _thread(page, item)).toList();
    } catch (e) {
      _issue(page, e);
      _changed();
      return _owns(page) ? searchLocal(query) : [];
    }
  }

  void _planIndex({bool immediate = false}) {
    _indexTimer?.cancel();
    if (_disposed || !_active) return;
    final delay = immediate
        ? Duration.zero
        : Duration(seconds: running || tasks.any((t) => t.running) ? 3 : 6);
    _indexTimer = Timer(delay, _readIndex);
  }

  Future<void> _readIndex() async {
    if (offline) {
      _planIndex();
      return;
    }
    final request = ++_indexRequest;
    final visible = _page;
    final version = visible.request;
    try {
      final data = await remote.get('/api/conversation-tabs/activity');
      if (_disposed || !_active || request != _indexRequest) return;
      if (data['data'] is! List || data['success'] == false) return;
      bool valid() => !_disposed && _active && request == _indexRequest;
      final indexed = await taskActivity(
        remote,
        data['data'],
        visibleTask: _owns(visible) ? visible.taskId : null,
        visibleActions: visible.pending,
        current: valid,
      );
      if (!valid()) return;
      final previous = _tasks;
      _tasks = indexed
          .where((e) => e.id.isNotEmpty && e.conversationId.isNotEmpty)
          .toList();
      _tasks.sort(
        (a, b) => a.running == b.running
            ? 0
            : a.running
            ? -1
            : 1,
      );
      final indexChanged = !_sameTasks(previous, _tasks);
      if (!indexChanged) _tasks = previous;
      if (indexChanged || !_completions.initialized) {
        _completions.update(_tasks);
      }
      if (!_owns(visible) ||
          loading ||
          sending ||
          lane == Lane.asta ||
          !visible.started) {
        if (indexChanged) _changed();
        return;
      }
      final oldTitle = visible.title;
      var hydrated = false;
      bool same(TaskInfo t) =>
          t.workspaceId == visible.workspace && t.lane == visible.lane;
      final byId = {
        for (final task in _tasks.where(same)) task.conversationId: task,
      };
      final old = {
        for (final task in previous.where(same)) task.conversationId: task,
      };
      final current = byId[visible.id];
      final changed = byId.values.any(
        (t) =>
            old[t.conversationId]?.id != t.id ||
            old[t.conversationId]?.title != t.title ||
            old[t.conversationId]?.status != t.status,
      );
      if (changed && !_historyBusy) unawaited(refreshHistory());
      // Another client may have started and finished an entire turn between
      // polls. A previously unseen terminal run is also a reason to hydrate.
      final advanced =
          current != null &&
          (current.running ||
              current.id != visible.archive.seenTask ||
              current.status != visible.archive.seenStatus);
      if (current != null &&
          current.title.isNotEmpty &&
          version == visible.request) {
        visible.title = current.title;
      }
      if (advanced &&
          current.id != taskId &&
          version == visible.request &&
          !visible.saving &&
          visible.submission == null &&
          !visible.refreshing) {
        final sync = ++visible.request;
        _showProgress(visible, sync);
        try {
          await _snapshot(visible, owner: sync);
          if (_requestOwns(visible, sync)) {
            visible.archive.seenTask = current.id;
            visible.archive.seenStatus = current.status;
            hydrated = true;
          }
        } finally {
          if (_requestOwns(visible, sync)) {
            _finishProgress(visible, sync);
            _planPoll(visible);
          }
        }
      }
      if (indexChanged || hydrated || visible.title != oldTitle) _changed();
    } catch (_) {
      // A failed index must not retire active tasks or affect the active stream.
    } finally {
      if (!_disposed && request == _indexRequest) _planIndex();
    }
  }

  // Show recovery only for an actual catch-up request. Ordinary tool updates
  // can also require a snapshot, without ever losing the live cursor.
  void _showProgress(_View page, int request) {
    if (!_requestOwns(page, request) || page.progressRequest == request) return;
    page.progressRequest = request;
    _changed();
  }

  void _finishProgress(_View page, int request) {
    if (!_owns(page) || page.progressRequest != request) return;
    page.progressRequest = null;
    if (page.request == request) _changed();
  }

  Future<void> _snapshot(_View page, {int? owner, Future<void>? input}) async {
    final request = owner ?? ++page.request;
    // Idle Host snapshots omit the completed task. Only a result known before
    // this request can safely be associated with the returned history.
    final unread = _completions.unread(page.scope);
    _timer?.cancel();
    if (page.lane == Lane.asta) {
      await Future.wait<void>([
        if (input != null) input,
        if (page.archive.read != null) page.archive.read!,
      ]);
      if (!_requestOwns(page, request)) return;
      await _astaSnapshot(page, request);
    } else {
      final id = page.id;
      if (id == null) return;
      final path = page.lane == Lane.chat
          ? '/api/chat/conversations/${pathPart(id)}'
          : '/api/conversations/${pathPart(id)}/bootstrap';
      Future<Row> fetch([String? token]) async {
        if (token == null) await page.archive.read;
        if (!_requestOwns(page, request)) return const {};
        final snapshot = row(
          (await remote.get(
            '$path?mobile_sync=${token ?? page.archive.query}',
            workspace: page.workspace,
          ))['data'],
        );
        if (!_requestOwns(page, request)) return const {};
        final chat = page.lane == Lane.chat;
        final doc = chat ? row(snapshot['document']) : snapshot;
        if (threadId(doc[chat ? 'id' : 'conversation_id']) != id ||
            (!chat && snapshot['workspace_id'] != page.workspace)) {
          throw FormatException(
            local('对话快照身份不匹配', 'Conversation snapshot mismatch'),
          );
        }
        return snapshot;
      }

      late Row view;
      await Future.wait<void>([
        if (input != null) input,
        fetch().then<void>((data) {
          view = data;
        }),
      ]);
      if (!_requestOwns(page, request)) return;
      try {
        for (
          var attempt = 0;
          row(view['mobile_history']).containsKey('recover');
          attempt++
        ) {
          try {
            view = await HistoryRows.recover(
              view,
              page.archive.base,
              chat: page.lane == Lane.chat,
              fetch: fetch,
            );
          } on HistoryChanged {
            if (!_requestOwns(page, request)) return;
            if (attempt >= 2)
              throw const RemoteError(503, 'History changed during sync');
            view = await fetch();
          }
          if (!_requestOwns(page, request)) return;
        }
        _apply(page, view, fresh: true);
      } on InvalidDelta {
        if (!_requestOwns(page, request)) return;
        final complete = await fetch('v2');
        if (!_requestOwns(page, request)) return;
        page.archive.base = null;
        _apply(page, complete, fresh: true);
      }
    }
    if (!_requestOwns(page, request)) return;
    if (unread != null &&
        page.taskId == null &&
        _completions.unread(page.scope) == unread) {
      page.archive.seenTask = unread;
      page.archive.seenStatus = 'succeeded';
    }
    page.rebase = false;
    page.cached = false;
    page.offline = false;
    page.failures = 0;
    page.started = true;
    final accepted = page.submission;
    if (!page.sending &&
        accepted != null &&
        accepted.acceptedId == page.id &&
        page.id != null) {
      _completeSubmission(page, accepted);
    }
    _rememberThread(page);
    if (page.lane == Lane.asta) _fillAsta(page);
  }

  void _apply(_View page, Row view, {bool fresh = false}) {
    final chat = page.lane == Lane.chat;
    final display = row(view['display']);
    final wireDoc = chat ? row(view['document']) : view;
    final id = threadId(wireDoc[chat ? 'id' : 'conversation_id']);
    if (id.isEmpty ||
        id != page.id ||
        (!chat && view['workspace_id'] != page.workspace) ||
        wireDoc['messages'] is! List ||
        display.isEmpty) {
      throw FormatException(
        local('对话快照身份不匹配', 'Conversation snapshot mismatch'),
      );
    }
    final history = HistoryRows.merge(view, wireDoc, page.archive.base);
    final doc = {...wireDoc, 'messages': history.messages};
    final meta = row(doc[chat ? 'metadata' : 'meta']);
    final task = row(display['task']);
    final cursor = number(display['next_event_idx'], -1);
    if (cursor < 0) {
      throw FormatException(local('对话游标无效', 'Invalid conversation cursor'));
    }
    final running = _activeTask(task['status']);
    final state = row(display['state']);
    final turn = optional(task['task_id']);
    if ((running && turn == null) ||
        (task['conversation_id'] != null &&
            threadId(task['conversation_id']) != id) ||
        (!chat &&
            task['workspace_id'] != null &&
            task['workspace_id'] != page.workspace)) {
      throw FormatException(local('任务身份不匹配', 'Task scope mismatch'));
    }
    if (page.taskId != turn || page.taskId == null) {
      page.checkpoint = 0;
      page.reuse.clearLive();
    }
    // Always accept this snapshot's cursor, controls and live state. A fresh
    // bootstrap does not imply that the committed messages have changed.
    final context = (turn, running, page.leaf, conversationLanguage);
    final treeChanged =
        chat &&
        (fresh ||
            page.tree == null ||
            !sameWire(
              row(row(page.tree!.document['metadata'])['chat']),
              row(meta['chat']),
            ));
    if (!identical(history, page.archive.base) ||
        page.committedContext != context ||
        page.submission != null ||
        treeChanged) {
      final tree = chat ? ChatTree(doc) : null;
      if (tree != null && !tree.nodes.containsKey(page.leaf)) page.leaf = null;
      final submission = page.submission;
      if (tree != null && submission != null && submission.hasBubble) {
        final accepted = tree.acceptedUser(submission.operation);
        if (accepted != null) page.aliases[accepted] = submission.bubble.id;
      }
      final past = tree?.path(page.leaf) ?? history.messages;
      final followUps = _followUps[page.scope];
      if (!chat && followUps != null) {
        if (!running || turn == followUps.task) {
          followUps.reconcile(past, page.aliases);
        }
        if (!running || turn != followUps.task || followUps.pending.isEmpty) {
          _followUps.remove(page.scope);
        }
      }
      page.committed = historyItems(
        history: past,
        lane: page.lane,
        workspace: page.workspace,
        conversation: id,
        aliases: page.aliases,
        tree: tree,
        active: running,
        reuse: page.reuse,
      );
      page.tree = tree;
      page.committedContext = (turn, running, page.leaf, conversationLanguage);
      if (chat) _bindRows(page, page.committed);
    }
    page.archive.capture(history, meta, display);
    if (turn != null) {
      page.archive.seenTask = turn;
      page.archive.seenStatus = str(task['status']);
    }
    page.title = str(chat ? doc['title'] : meta['title'], page.title);
    page.controls.apply(view, doc, meta, state, chat);
    page.settings = {
      for (final k in [
        'model_key',
        'thinking_mode',
        'reasoning_effort',
        'run_mode',
        'network_enabled',
        'chatgpt_fast_mode',
        'ultra_selected',
        'work_mode',
        'permission_mode',
        'execution_mode',
        'network_permission',
      ])
        if (meta.containsKey(k)) k: meta[k],
    };
    page.automatedReview = null;
    page.pending = parseActions(
      state,
      page.workspace,
      running ? turn : null,
      conversation: id,
      onAutomaticReview: (label) => page.automatedReview ??= label,
    );
    _bindRows(page, page.pending);
    page.liveTools = [
      for (final message in rows(display['messages']))
        for (final action in rows(message['actions']))
          if (action['type'] == 'tool') action,
    ];
    page.mergeLive(
      page.leaf == null
          ? liveItems(display, page.lane, page.workspace, reuse: page.reuse)
          : const [],
    );
    page.taskId = running ? turn : null;
    page.stopping = running && task['status'] == 'cancel_requested';
    page.cursor = cursor;
    page.activity = null;
    if (!chat) _recoverGuidance(page, row(view['runtime_queue']));
  }

  void _planPoll(_View page, {bool now = false}) {
    if (!_owns(page)) return;
    _timer?.cancel();
    if (!_active ||
        page.loading ||
        page.refreshing ||
        page.sending ||
        page.saving) {
      return;
    }
    final continuous = page.taskId != null || page.lane == Lane.asta;
    if (!continuous && !page.rebase && !page.offline) return;
    final delay = now
        ? 0
        : page.failures > 0 || page.offline
        ? 600 * (1 << page.failures.clamp(1, 4))
        : page.lane == Lane.asta && page.taskId == null
        ? 1800
        : page.pending.isNotEmpty
        ? 850
        : 180;
    _timer = Timer(Duration(milliseconds: delay), () => _poll(page));
  }

  Future<void> _poll(_View page) async {
    if (!_owns(page) || !_active) return;
    final request = ++page.request;
    final task = page.taskId;
    final reconnecting = page.offline;
    final before = _PollState(this, page);
    try {
      if (reconnecting || page.rebase) _showProgress(page, request);
      if (page.rebase || !page.started || (page.offline && task == null)) {
        final cold = !page.started;
        if (cold || page.id == null) {
          await _prepare(page);
          if (!_requestOwns(page, request)) return;
        }
        if (page.id == null && page.lane != Lane.asta) {
          page.started = true;
          page.offline = false;
          page.rebase = false;
        } else {
          await _snapshot(page, owner: request);
        }
        if (!_requestOwns(page, request)) return;
        if (cold) {
          _remember(page);
          unawaited(refreshHistory());
        }
      } else if (page.lane == Lane.asta) {
        await _astaTick(page, request);
      } else if (task != null) {
        final chat = page.lane == Lane.chat;
        final route = chat ? '/api/chat/tasks' : '/api/tasks';
        final data = row(
          (await remote.get(
            '$route/${pathPart(task)}?from=${page.cursor}'
            '${chat ? '&mobile_sync=${page.archive.query}' : ''}',
            workspace: page.workspace,
          ))['data'],
        );
        if (!_requestOwns(page, request) || !_active || page.taskId != task) {
          return;
        }
        if (data['task_id'] != task ||
            threadId(data['conversation_id']) != page.id ||
            (!chat && data['workspace_id'] != page.workspace)) {
          throw FormatException(local('任务身份不匹配', 'Task scope mismatch'));
        }
        final events = rows(data['events']).toList(growable: false);
        for (final event in events) {
          if (event['type'] == 'token_update') {
            page.controls.tokens(row(event['data']));
          }
        }
        final previous = page.cursor;
        final next = number(data['next_offset'], -1);
        final terminal = !_activeTask(data['status']);
        final error = optional(data['error']);
        final gap = next < previous || number(data['window_start']) > previous;
        if (chat && row(data['view']).isNotEmpty) {
          final view = row(data['view']);
          if (row(view['mobile_history']).containsKey('recover')) {
            _showProgress(page, request);
            await _snapshot(page, owner: request);
          } else {
            _apply(page, view);
          }
        } else if (!chat &&
            !terminal &&
            next > previous &&
            number(data['window_start']) <= previous &&
            number(data['committed_event_offset']) <= previous &&
            _appendCompression(page, events, next)) {
          page.cursor = next;
        } else if (terminal ||
            chat ||
            gap ||
            number(data['committed_event_offset']) > previous ||
            !_acceptLiveBatch(page, data, events, next)) {
          // Never rebuild committed history from a bounded event ring.
          if (gap) _showProgress(page, request);
          await _snapshot(page, owner: request);
          if (!_requestOwns(page, request)) return;
        } else {
          page.cursor = next;
          page.stopping = data['cancel_requested'] == true;
          if (events.isNotEmpty && data['content_blocks'] is List) {
            final display = blockDisplay(data, tools: page.liveTools);
            final blocks = liveItems(
              display,
              page.lane,
              page.workspace,
              reuse: page.reuse,
            );
            if (blocks.isNotEmpty) {
              page.archive.display = display;
              page.mergeLive(blocks);
            }
          }
        }
        if (!_requestOwns(page, request)) return;
        if (terminal) {
          page.archive.seenTask = task;
          page.archive.seenStatus = str(data['status']);
          if (chat) _rememberThread(page);
          if (error != null && data['status'] == 'failed') page.error = error;
          unawaited(refreshHistory());
          _planIndex(immediate: true);
        }
      }
      if (!_requestOwns(page, request)) return;
      page.failures = 0;
      if (page.taskId != null || page.archive.dirty) _saveHistory(page);
      if (reconnecting) {
        if (page.submission == null) page.error = null;
        if (_historyCached && !_historyBusy) unawaited(refreshHistory());
        _planIndex(immediate: true);
      }
      page.offline = false;
      final after = _PollState(this, page);
      if (!before.samePage(after)) {
        _changed();
      } else if (before.body != after.body) {
        _changed(transcriptOnly: true);
      }
    } catch (e) {
      if (!_requestOwns(page, request)) return;
      if (e is InvalidDelta) {
        page.archive.base = null;
        page.rebase = true;
      } else if (e is RemoteError && e.status == 404 && task != null) {
        page.rebase = true;
      } else if (e is RemoteError && (e.status == 0 || e.status >= 500)) {
        page.offline = true;
      } else {
        _issue(page, e);
      }
      page.failures++;
      _changed();
    } finally {
      _finishProgress(page, request);
      if (_requestOwns(page, request)) _planPoll(page);
    }
  }

  // Only append to a stream established by a snapshot at a known cursor.
  // A gap, retry, commit or different summary still requires a new snapshot.
  bool _appendCompression(_View page, List<Row> events, int next) {
    final tail = page.items.lastOrNull;
    if (!page.controls.compressing ||
        tail == null ||
        !tail.streaming ||
        tail.category != 'compression' ||
        events.length != next - page.cursor) {
      return false;
    }
    final text = StringBuffer(tail.text);
    for (final (i, event) in events.indexed) {
      final delta = row(event['data']);
      if (event['type'] != 'compression_delta' ||
          event['idx'] != page.cursor + i ||
          delta['text'] is! String ||
          'compression:${delta['summary_id']}' != tail.id) {
        return false;
      }
      text.write(delta['text']);
    }
    page.archive.display = {
      ...page.archive.display,
      'state': {
        'compression': {
          'in_progress': true,
          'stream': {
            'summary_id': tail.id.substring('compression:'.length),
            'content': text.toString(),
          },
        },
      },
    };
    page.items = [
      ...page.items.take(page.items.length - 1),
      ChatItem(
        id: tail.id,
        role: tail.role,
        category: tail.category,
        label: tail.label,
        streaming: true,
        text: text.toString(),
      ),
    ];
    return true;
  }

  bool _acceptLiveBatch(_View page, Row data, List<Row> events, int next) {
    if (!events.any((event) => _mustSync(str(event['type'])))) return true;
    if (page.controls.compressing ||
        page.pending.isNotEmpty ||
        page.automatedReview != null ||
        page.archive.base == null) {
      return false;
    }
    final updated = advanceToolActions(
      previous: page.liveTools,
      data: data,
      events: events,
      cursor: page.cursor,
      next: next,
    );
    if (updated == null) return false;
    page.liveTools = updated;
    return true;
  }

  bool _mustSync(String type) =>
      type.startsWith('tool_') ||
      type == 'auto_approval_progress' ||
      type.startsWith('user_question') ||
      type.startsWith('plan_approval') ||
      type.startsWith('compression_') ||
      const {
        'update_action',
        'api_request_start',
        'user_message',
        'conversation_changed',
        'compression_finished',
        'stream_reset',
      }.contains(type);

  void _mergeAsta(_View page, Row data, {bool older = false}) {
    page.archive.dirty = true;
    for (final entry in rows(data['messages'])) {
      final id = str(entry['id']);
      if (id.isEmpty || older && page.timeline.containsKey(id)) continue;
      page.timeline[id] = entry;
    }
    if (!older) page.revision = number(data['revision'], page.revision);
    final sorted = page.timeline.values.toList()
      ..sort((a, b) => number(a['sequence']).compareTo(number(b['sequence'])));
    page.pending = [];
    page.items = astaItems(
      sorted,
      page.pending,
      page.taskId,
      aliases: page.aliases,
    );
    _bindRows(page, page.pending);
  }

  void _applyAsta(_View page, Row state, [Row? data]) {
    page.asta = state;
    page.id = optional(state['conversation_id']);
    page.title = str(state['name'], 'Asta');
    page.settings = {'model_key': row(state['settings'])['model']};
    page.taskId = state['running'] == true ? optional(state['task_id']) : null;
    page.astaActivity.receive(
      task: page.taskId,
      state: state,
      timeline: page.timeline,
      changes: rows(data?['messages']),
      aliases: page.aliases,
    );
    if (data != null) _mergeAsta(page, data);
    if (optional(state['error']) != null) page.error = str(state['error']);
  }

  Future<void> _astaSnapshot(_View page, int request) async {
    final state = await remote.get('/api/asta');
    if (!_requestOwns(page, request)) return;
    if (state['resetting'] == true)
      throw const RemoteError(503, 'Asta is resetting');
    final revision = number(state['revision'], -1);
    final same =
        page.id != null &&
        page.id == state['conversation_id'] &&
        page.revision <= revision &&
        (page.timeline.isNotEmpty || page.archive.base != null);
    if (same && revision == page.revision) {
      _applyAsta(page, state, const {});
      return;
    }
    final data = await remote.get(
      same
          ? '/api/asta/changes?after=${page.revision}'
          : '/api/asta/messages?limit=60',
    );
    if (!_requestOwns(page, request)) return;
    if (data['messages'] is! List ||
        number(data['revision'], -1) < revision ||
        data['conversation_id'] != null &&
            data['conversation_id'] != state['conversation_id']) {
      throw const RemoteError(503, 'Asta history changed');
    }
    if (!same) {
      if (page.id != null && page.id != state['conversation_id'])
        _forgetHistory(page);
      page.timeline.clear();
      page.before = data['before'] as int?;
      page.older = data['has_more'] == true;
    }
    _applyAsta(page, state, data);
  }

  Future<void> _astaTick(_View page, int request) async {
    final state = await remote.get('/api/asta');
    if (!_requestOwns(page, request)) return;
    if (state['resetting'] == true ||
        state['conversation_id'] != page.id ||
        number(state['revision']) < page.revision) {
      page.rebase = true;
      return;
    }
    if (number(state['revision']) > page.revision) {
      final data = await remote.get('/api/asta/changes?after=${page.revision}');
      if (!_requestOwns(page, request)) return;
      if (data['messages'] is! List ||
          number(data['revision'], -1) < page.revision ||
          data['conversation_id'] != null &&
              data['conversation_id'] != page.id) {
        page.rebase = true;
        return;
      }
      _applyAsta(page, state, data);
      if (page.taskId == null) _rememberThread(page);
    } else {
      _applyAsta(page, state);
    }
  }

  // Fetch the latest page first. Fill older pages behind it, without moving
  // the revision forward past edits to the visible tail.
  void _fillAsta(_View page) {
    if (!_owns(page) || !page.older || page.archive.filling) return;
    page.archive.filling = true;
    unawaited(() async {
      try {
        while (_owns(page) &&
            _active &&
            page.older &&
            !page.rebase &&
            !page.offline) {
          final previous = page.before;
          await _older(background: true);
          if (!_owns(page) || page.before == previous) break;
          await Future<void>.delayed(const Duration(milliseconds: 40));
        }
      } finally {
        page.archive.filling = false;
        if (_owns(page) && page.archive.dirty) _saveHistory(page, force: true);
      }
    }());
  }

  Future<void> _older({bool background = false}) async {
    final page = _page;
    if (page.loadingOlder ||
        page.lane != Lane.asta ||
        !page.older ||
        page.before == null) {
      return;
    }
    page.loadingOlder = true;
    _changed();
    final id = page.id;
    final before = page.before!;
    try {
      final data = await remote.get(
        '/api/asta/messages?limit=${background ? 200 : 60}&before=$before',
      );
      if (!_owns(page) ||
          page.id != id ||
          page.before != before ||
          page.rebase ||
          data['conversation_id'] != null && data['conversation_id'] != id)
        return;
      final next = data['before'] as int?;
      if (data['has_more'] == true && (next == null || next >= before)) return;
      page.before = next;
      page.older = data['has_more'] == true;
      _mergeAsta(page, data, older: true);
      _saveHistory(page, force: !background || !page.older);
    } catch (e) {
      if (!background) _issue(page, e);
    } finally {
      if (_owns(page)) {
        page.loadingOlder = false;
        _changed();
      }
    }
  }
}
