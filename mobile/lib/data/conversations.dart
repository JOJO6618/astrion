import 'dart:async';
import 'dart:io' show File;

import 'package:flutter/foundation.dart';

import '../network/remote.dart';
import 'asta_activity.dart';
import 'attachment_downloads.dart';
import 'cache.dart';
import 'completion_marks.dart';
import 'display.dart';
import 'entities.dart';
import 'history_delta.dart';
import 'thread_store.dart';
import 'message_origin.dart' show messageSource;
import 'messages.dart';
import 'pending_activity.dart';
import 'session.dart';
import 'tool_deltas.dart';
import 'wire.dart';

export 'entities.dart';
export 'wire.dart' show setConversationLocale;

part 'commands.dart';
part 'conversation_controls.dart';
part 'context_usage.dart';
part 'history_cache.dart';
part 'model_settings.dart';
part 'pinned.dart';
part 'sidebar.dart';
part 'polling.dart';
part 'poll_updates.dart';
part 'submission.dart';

/// A view owns all responses, including error and finally paths. Opening the
/// same conversation twice produces different owners. A request for the task
/// index is independent from the visible page, just like the desktop sidebar.
class _View {
  final owner = Object();
  final archive = _HistoryState();
  MessageReuse reuse = MessageReuse();
  Object? committedContext;
  _View(this.lane, this.workspace, this.id);
  final Lane lane;
  final String? workspace;
  String? id;
  String get route => '${lane.name}:${workspace ?? ""}';
  String get scope => '$route:${id ?? "new"}';
  String title = '';
  String? taskId;
  String? error;
  String? activity;
  String? automatedReview;
  String? leaf;
  bool loading = true, refreshing = false, saving = false;
  bool get sending => submission?.transmitting ?? false;
  bool stopping = false, started = false, offline = false, rebase = false;
  bool loadingOlder = false, older = false;
  bool cached = false, historyRead = false;
  bool reopening = false;
  int? before, progressRequest;
  int cursor = 0, checkpoint = 0, revision = 0, failures = 0, request = 0;
  Row settings = {};
  final controls = _ControlState();
  String? previousConversation;
  bool draftModelSelected = false;
  Row asta = {};
  final astaActivity = AstaActivity();
  List<ModelChoice> models = const [];
  ChatTree? tree;
  List<ChatItem> committed = const [];
  List<ChatItem> items = const [];
  List<Row> liveTools = const [];
  List<PendingAction> pending = const [];
  final Map<String, String> aliases = {};
  final sentImages = <(String, String), WeakReference<Uint8List>>{};
  final Map<String, Row> timeline = {};
  final Set<String> recovered = {};
  bool savingRecovery = false;
  _Submission? submission;
}

class Conversations extends ChangeNotifier {
  Conversations(this.remote)
    : _journal = RecoveryJournal(remote.scope),
      _completions = CompletionMarks(remote.scope),
      _threads = ThreadStore(remote.scope),
      _local = LocalViews(remote.scope);

  final Remote remote;
  final CompletionMarks _completions;
  final RecoveryJournal _journal;
  final ThreadStore _threads;
  final _downloads = AttachmentDownloads();
  final LocalViews _local;
  // A delivery belongs to the Host scope which created it even if the
  // interface navigates away during an upload or while awaiting the receipt.
  final _outgoing = <String, _Submission>{};
  final _followUps = <String, _FollowUps>{};
  _View _page = _View(Lane.chat, null, null);
  bool _disposed = false, _active = true, _starting = false;
  int _indexRequest = 0, _historyRequest = 0;
  Future<void>? _catalogFlight;
  bool _historyBusy = false, _more = false, _historyCached = false;
  String? _workspace;
  Timer? _indexTimer, _timer;
  Row _catalog = {};
  Set<String> _hiddenModels = const {};
  List<ModelChoice>? _filteredSource;
  List<ModelChoice> _filteredModels = const [];
  bool _lastChatFastMode = false;
  int _modelRefresh = 0;
  List<Workspace> _workspaces = const [];
  List<ThreadInfo> _history = const [];
  final _sidebar = <String?, _Section>{};
  final _sidebarUpdates = _SidebarUpdates();
  final _pins = _PinnedThreads();
  bool _showChat = true;
  bool get showChat => _showChat;
  String _sidebarQuery = '';
  int _sidebarRevision = 0;
  bool _sidebarRequested = false;
  Timer? _searchDelay;
  String _compact = 'hide_all';
  int _preferencesRevision = 0;
  String _userName = '';
  bool _customNames = true;
  String get welcomeName => _customNames ? _userName : '';

  // A retry or a workspace selection can replace the request owner while the
  // user is still looking at the same blank page. Never reuse this for IO.
  Object _welcomeOwner = Object();
  Object get welcomeOwner => _welcomeOwner;
  final _projection = MessageProjection();
  List<TaskInfo> _tasks = const [];

  Lane get lane => _page.lane;
  Lane get homeLane => !showChat
      ? Lane.agent
      : lane != Lane.asta
      ? lane
      : _journal.homeLane == Lane.agent.name && _workspace != null
      ? Lane.agent
      : Lane.chat;
  String? get conversationId => _page.id;
  String? get workspaceId => _workspace;
  String get title => _page.title;
  String? get taskId => _page.taskId;
  String? get error => _page.error;
  bool get offline => _page.offline;

  /// Read-only, projected preview while we wait for the selected Host.
  bool get cached => _page.cached;
  bool get historyCached => _historyCached;
  bool get loading => _page.loading;
  bool get refreshing => _page.refreshing;
  // An in-memory conversation can be stale without having come from disk.
  // Keep this separate from cached, which also disables editing and actions.
  bool get syncingProgress =>
      _page.progressRequest == _page.request ||
      (_page.reopening && loading) ||
      (refreshing &&
          !cached &&
          (conversationId != null || lane == Lane.asta)) ||
      (refreshing && offline);
  bool get running => taskId != null;
  bool get sending => _page.sending;
  bool get recovering => _page.rebase;
  bool get stopping => _page.stopping;

  /// Only the beginning of a work turn owns this slot. A subsequent model
  /// request after a tool call must keep the tool caption instead.
  bool get waitingForFirstContent {
    if ((!running && !sending) ||
        _page.astaActivity.bubble != null ||
        loading ||
        cached ||
        offline ||
        stopping ||
        failedSubmission ||
        compressing ||
        pending.isNotEmpty ||
        automatedReview != null ||
        _page.leaf != null) {
      return false;
    }
    // An accepted task can be bound before its first snapshot arrives. Keep
    // the original row in place until actual content replaces the placeholder.
    final placeholder = rows(_page.archive.display['messages']).lastOrNull;
    final waiting =
        running &&
        placeholder?['awaitingFirstContent'] == true &&
        rows(placeholder?['actions']).isEmpty;
    for (final item in messages.reversed) {
      if (item.category == 'compression' || item.failed || item.interrupted) {
        return false;
      }
      if (item.startsWork || (item.role == 'user' && item.source.isEmpty)) {
        return item.elapsed == null && (waiting || item.role == 'user');
      }
      if (item.role == 'user' && item.source == 'guidance') continue;
      if (item.role == 'notice' || item.role == 'boundary') continue;
      if (item.role == 'assistant' && item.text.isEmpty && item.files.isEmpty) {
        continue;
      }
      return false;
    }
    return waiting;
  }

  bool get loadingMore => _historyBusy;
  bool get hasMore => _more;
  bool get hasOlderMessages => _page.older;
  bool get loadingOlderMessages => _page.loadingOlder;
  String? get activity => _page.activity;
  String? get automatedReview => _page.automatedReview;
  bool get astaEnabled => row(_page.asta['settings'])['enabled'] == true;
  bool get canSend =>
      _page.started &&
      !cached &&
      !_page.rebase &&
      !loading &&
      !sending &&
      !_page.saving &&
      !stopping &&
      _page.submission == null &&
      (lane != Lane.chat || !running) &&
      (lane != Lane.asta || astaEnabled) &&
      (lane != Lane.agent || workspaceId != null);
  bool get canStop =>
      running && lane != Lane.asta && !stopping && !sending && !_page.saving;
  bool get canRetry =>
      _page.started &&
      !cached &&
      !sending &&
      _page.submission?.retryable == true;
  bool get failedSubmission => !sending && _page.submission != null;
  List<PickedFile> get failedFiles => _page.submission?.files ?? const [];
  String get draft => _journal.draft(_page.scope);
  List<ThreadInfo> get history => _history;
  List<HistorySection> get sections => _sections();

  // Capture the exact page and run at build time. A late frame must never
  // acknowledge a different page or a later reply in the same conversation.
  VoidCallback? get completionReceipt {
    final page = _page;
    final task = page.archive.seenTask;
    if (task == null ||
        page.id == null ||
        _completions.viewed(page.scope, task)) {
      return null;
    }
    bool ready() =>
        _owns(page) &&
        _active &&
        page.started &&
        !page.loading &&
        !page.cached &&
        !page.offline &&
        page.taskId == null &&
        page.archive.seenTask == task &&
        page.archive.seenStatus == 'succeeded';
    if (!ready()) return null;
    return () {
      if (!ready()) return;
      final marked = _completions.unread(page.scope) == task;
      _completions.markViewed(page.scope, task);
      if (marked) _sidebarChanged();
    };
  }

  String get sidebarQuery => _sidebarQuery;
  void setSidebarQuery(String query) => _setSidebarQuery(query);
  Future<void> refreshSidebar({String query = ''}) => _refreshSidebar(query);
  Future<void> refreshSection(String? workspaceId) => _readSection(workspaceId);
  Future<void> loadMoreHistory(String? workspaceId) =>
      _readSection(workspaceId, more: true);

  final _contextPrefs = _ContextPreferences();
  String get compactMessageDisplay => _compact;
  void setCompactMessageDisplay(String value) {
    _preferencesRevision++;
    if (!compactModes.contains(value) || _compact == value) return;
    _compact = value;
    _changed();
  }

  void setDisplayPreferences(Row data) {
    if (_disposed) return;
    final formerName = welcomeName;
    if (data.containsKey('user_name')) {
      _userName = str(data['user_name']).trim().replaceAll(RegExp(r'\s+'), ' ');
    }
    if (data['use_custom_names'] is bool) {
      _customNames = data['use_custom_names'] == true;
    }
    if (_contextPrefs.update(data) || formerName != welcomeName) _changed();
    if (data['compact_message_display'] is String) {
      setCompactMessageDisplay(str(data['compact_message_display']));
    }
    if (data['hidden_models'] is List) {
      setHiddenModels(strings(data['hidden_models']));
    }
  }

  Future<void> refreshDisplayPreferences() async {
    final revision = ++_preferencesRevision;
    try {
      final prefs = await remote.get('/api/personalization');
      if (!_disposed && revision == _preferencesRevision) {
        setDisplayPreferences(row(prefs['data']));
      }
    } catch (_) {
      // Keep the last in-memory setting on older Hosts or while disconnected.
    }
  }

  List<ChatItem> get displayMessages => projectMessages();
  ({List<ChatItem> rows, Map<String, String> replies, String? liveSummary})
  transcript({required bool foldWork}) {
    final rows = projectMessages(foldWork: foldWork);
    final invitations = _handoffs(_page);
    final bubble = _page.astaActivity.bubble;
    return (
      rows: invitations.isEmpty && bubble == null
          ? rows
          : [...rows, ...invitations, if (bubble != null) bubble],
      replies: _projection.replies,
      liveSummary: _projection.liveSummary,
    );
  }

  Future<void> chooseHandoff(ChatItem item, {required bool accept}) =>
      _decideHandoff(item, accept);

  List<ChatItem> projectMessages({String? compact, bool foldWork = true}) =>
      _projection.build(
        messages,
        lane: lane,
        active:
            running ||
            sending ||
            recovering ||
            (cached && _page.archive.cachedActive),
        compact: compact ?? compactMessageDisplay,
        foldWork: foldWork,
      );
  List<Workspace> get workspaces => _workspaces;
  List<ModelChoice> get models {
    final source = _page.models;
    if (_hiddenModels.isEmpty) return source;
    // Page preparation, preview and refresh each replace the whole catalogue.
    if (!identical(source, _filteredSource)) {
      _filteredSource = source;
      _filteredModels = List.unmodifiable(
        source.where((m) => !_hiddenModels.contains(m.key)),
      );
    }
    return _filteredModels;
  }

  void setHiddenModels(List<String> keys) {
    final next = keys.toSet();
    if (_disposed || setEquals(next, _hiddenModels)) return;
    _hiddenModels = next;
    _filteredSource = null;
    _filteredModels = const [];
    if (_page.started) _ensureDraftModel(_page);
    _changed();
  }

  Future<void> refreshSettings() => _refreshModels();
  Object get modelOwner => _page.owner;
  bool get modelBusy =>
      _disposed ||
      !_page.started ||
      _page.saving ||
      _page.refreshing ||
      loading ||
      cached ||
      sending ||
      offline ||
      recovering ||
      stopping;
  bool get swarm =>
      lane == Lane.agent && _page.settings['ultra_selected'] == true;
  bool get chatgptFastMode => _page.settings['chatgpt_fast_mode'] == true;
  List<PendingAction> get pending => _page.pending;
  List<TaskInfo> get tasks => _tasks;
  String? get model => optional(_page.settings['model_key']);
  String? get effort => optional(_page.settings['reasoning_effort']);
  bool get thinking => _page.settings['thinking_mode'] == true;
  bool get network => _page.settings['network_enabled'] == true;
  List<ChatItem> get messages {
    final op = _page.submission;
    final queue = _followUps[_page.scope];
    final pending = queue != null && queue.task == _page.taskId
        ? queue.pending
        : const <ChatItem>[];
    final sending =
        op != null &&
        op.hasBubble &&
        !_page.items.any((m) => m.id == 'user:${op.operation}') &&
        !pending.any((m) => m.id == 'user:${op.operation}');
    if (!sending && pending.isEmpty) return _page.items;
    return [..._page.items, ...pending, if (sending) op.bubble];
  }

  bool _owns(_View page) => !_disposed && identical(page, _page);
  bool _requestOwns(_View page, int id) => _owns(page) && page.request == id;
  // Existing observers still receive every visible change. The page can skip
  // global rebuilds while a body-only change is being dispatched.
  bool _transcriptOnly = false;
  bool get transcriptOnly => _transcriptOnly;

  void _changed({bool transcriptOnly = false}) {
    if (_disposed) return;
    final previous = _transcriptOnly;
    _transcriptOnly = transcriptOnly;
    try {
      notifyListeners();
    } finally {
      _transcriptOnly = previous;
    }
  }

  void _issue(_View page, Object cause) {
    if (!_owns(page)) return;
    if (page.id != null &&
        cause is RemoteError &&
        (cause.status == 401 || cause.status == 403)) {
      _forgetHistory(page);
    }
    page.error = switch (cause) {
      RemoteError e => e.message,
      FormatException e => e.message,
      _ => local('无法加载，请重试', 'Could not load. Please retry.'),
    };
    if (cause is RemoteError && (cause.status == 0 || cause.status >= 500)) {
      page.offline = true;
    }
  }

  void clearError() {
    _page.error = null;
    _changed();
  }

  Future<void> start() async {
    if (_disposed || _starting) return;
    _starting = true;
    _threads.maintain();
    unawaited(AttachmentDownloads.prepare());
    final initial = _page;
    try {
      await Future.wait([
        _journal.read(),
        _completions.restore(),
        _primeLists(),
        _local.workspaces().then((items) {
          if (!_owns(initial)) return;
          _workspaces = items;
          _primeWorkspaces();
        }),
      ]);
      if (!_owns(initial)) return;
      final previous =
          Lane.values.where((l) => l.name == _journal.lane).firstOrNull ??
          Lane.chat;
      final preferred = !showChat && previous == Lane.chat
          ? Lane.agent
          : previous;
      _workspace = _journal.workspace;
      if (preferred != Lane.chat) unawaited(refreshDisplayPreferences());
      // A cold Agent needs a selected workspace. All other modes, including
      // previously opened Agent workspaces, can be displayed immediately.
      if (preferred == Lane.agent && _workspace == null) {
        await _readCatalog();
        if (_owns(initial)) {
          await _navigate(preferred, workspace: _workspace, restore: true);
        }
      } else {
        final navigating = _navigate(
          preferred,
          workspace: _workspace,
          restore: true,
        );
        final selected = _page;
        await Future.wait([
          navigating,
          _readCatalog()
              .then((_) {
                if (_owns(selected)) {
                  _remember(selected);
                  _changed();
                }
              })
              .catchError((Object error) {
                if (_owns(selected) && _workspaces.isEmpty) {
                  _issue(selected, error);
                  _changed();
                }
              }),
        ]);
      }
    } catch (e) {
      if (_owns(initial)) {
        _issue(initial, e);
        initial.loading = false;
        _changed();
      }
    } finally {
      _starting = false;
      _planIndex(immediate: true);
      if (!_sidebarRequested) unawaited(_refreshPins());
    }
  }

  Future<void> _readCatalog() => _catalogFlight ??= _loadWorkspaces()
      .whenComplete(() => _catalogFlight = null);

  Future<void> _loadWorkspaces() async {
    final data = row((await remote.get('/api/host/workspaces'))['data']);
    final entries = [
      for (final w in rows(data['workspaces']))
        if (optional(w['workspace_id']) != null)
          Workspace(
            id: str(w['workspace_id']),
            name: str(w['label'], str(w['workspace_id'])),
            path: str(w['path']),
          ),
    ];
    String? preferred;
    if (entries.isNotEmpty && !entries.any((w) => w.id == _workspace)) {
      final selected = row((await remote.get('/api/workspace-view'))['data']);
      preferred = optional(row(selected['workspace'])['workspace_id']);
    }
    if (_disposed) return;
    _workspaces = entries;
    _local.rememberWorkspaces(entries);
    _updateSections();
    _primeWorkspaces();
    if (!entries.any((w) => w.id == _workspace) &&
        (lane != Lane.agent || _page.workspace == null)) {
      _workspace = entries.where((w) => w.id == preferred).firstOrNull?.id;
    }
    _changed();
  }

  void setShowChat(bool visible, {bool initial = false}) {
    if (_disposed || visible == _showChat) return;
    _showChat = visible;
    if (initial) return;
    _resetQuery(_sidebarQuery);
    if (!visible && lane == Lane.chat) {
      unawaited(switchLane(Lane.agent));
    } else {
      _changed();
    }
    if (visible) unawaited(_seedSection(_section(null)));
    if (_sidebarRequested) unawaited(_refreshSidebar(_sidebarQuery));
  }

  Future<void> switchWelcomeChat() async {
    if (!showChat ||
        lane != Lane.agent ||
        conversationId != null ||
        sending ||
        running) {
      return;
    }
    await _navigate(Lane.chat, keepWelcome: true);
  }

  Future<void> switchLane(Lane target) async {
    if (target == Lane.chat && !showChat) return;
    if (target != lane || !_page.started) {
      await _navigate(target, workspace: _workspace, restore: true);
    }
  }

  Future<void> switchWorkspace(String id, {bool fromWelcome = false}) async {
    if (!workspaces.any((w) => w.id == id)) return;
    if (fromWelcome &&
        (lane == Lane.asta ||
            conversationId != null ||
            sending ||
            running ||
            id == _page.workspace)) {
      return;
    }
    await _navigate(
      Lane.agent,
      workspace: id,
      restore: !fromWelcome,
      keepWelcome:
          (fromWelcome || lane == Lane.agent) && conversationId == null,
    );
  }

  Future<void> open(ThreadInfo thread) async {
    if (!_validRoute(thread)) return;
    if (offline &&
        cached &&
        thread.id == conversationId &&
        thread.lane == lane &&
        thread.workspaceId == _page.workspace) {
      return;
    }
    await _navigate(
      thread.lane,
      workspace: thread.workspaceId,
      id: thread.id,
      title: thread.title,
      runningHint: thread.running,
    );
  }

  Future<void> newThread() => _navigate(
    !showChat && lane == Lane.chat ? Lane.agent : lane,
    workspace: _workspace,
  );

  Future<void> _navigate(
    Lane target, {
    String? workspace,
    String? id,
    String title = '',
    bool restore = false,
    bool retryConnection = false,
    bool keepWelcome = false,
    bool runningHint = false,
  }) async {
    if (_disposed) return;
    final old = _page;
    if (old.taskId != null || old.archive.dirty) _saveHistory(old, force: true);
    _timer?.cancel();
    final page = _View(target, target == Lane.agent ? workspace : null, id);
    if (old.lane == Lane.chat && old.started && !old.cached) {
      _lastChatFastMode = old.settings['chatgpt_fast_mode'] == true;
    }
    if (!restore &&
        id == null &&
        target == Lane.agent &&
        old.route == page.route &&
        old.started &&
        !old.cached) {
      page.previousConversation = old.id;
    }
    page.title = title;
    if (restore || target == Lane.asta) page.id = _journal.selected(page.route);
    page.reopening =
        retryConnection && (page.id != null || target == Lane.asta);
    if (target == Lane.agent) _workspace = workspace;
    if (!retryConnection && (!keepWelcome || page.id != null)) {
      _welcomeOwner = page.owner;
    }
    _page = page;
    _local.select(page.route, page.scope);
    _historyRequest++;
    _historyBusy = false;
    if (old.route != page.route || target == Lane.asta) {
      _history = const [];
      _historyCached = false;
      _more = false;
    }
    if (_history.isEmpty &&
        target != Lane.asta &&
        (target != Lane.chat || showChat)) {
      unawaited(_previewHistory(page));
    }
    _startReading(page, runningHint: runningHint);
    page.submission =
        _outgoing[page.scope] ??
        _Submission.restore(_journal.payload(page.scope));
    if (old.offline &&
        !retryConnection &&
        (target != Lane.agent || workspace != null)) {
      // Browse local views immediately; the normal poller will verify the
      // remote account before attaching any fresh task or actionable state.
      page.offline = true;
      page.loading = false;
      _changed();
      _planPoll(page);
      return;
    }
    _changed();
    if (target != Lane.asta) unawaited(refreshHistory());
    try {
      if (target == Lane.agent && page.workspace == null) {
        await _readCatalog();
        if (!_owns(page)) return;
        if (_workspace != null) {
          await _navigate(
            target,
            workspace: _workspace,
            id: id,
            title: title,
            restore: restore,
            keepWelcome: true,
          );
          return;
        }
        // An empty directory is a valid welcome state. Leave the page
        // unstarted so it cannot send and a refresh can bind a new workspace.
        if (page.id == null) return;
      }
      if (page.id != null || page.lane == Lane.asta) {
        try {
          await _snapshot(page, input: _prepare(page));
        } on RemoteError catch (e) {
          if (!_owns(page)) return;
          if (e.status != 404 || target == Lane.asta) rethrow;
          _forgetHistory(page);
          if (restore) {
            await _navigate(target, workspace: page.workspace);
            return;
          }
          rethrow;
        }
      } else {
        await _prepare(page);
      }
      if (!_owns(page)) return;
      page.started = true;
      page.cached = false;
      if (page.submission != null && !page.sending) {
        page.error = local(
          '有一条消息尚未确认，请核对后重试',
          'One message is unconfirmed. Check it before retrying.',
        );
      }
      _remember(page);
    } catch (e) {
      _issue(page, e);
      if (_owns(page) &&
          page.offline &&
          page.id != null &&
          !page.cached &&
          page.items.isEmpty) {
        await _previewThread(page);
      }
    } finally {
      if (_owns(page)) {
        page.loading = false;
        page.refreshing = false;
        _changed();
        _planPoll(page);
      }
    }
  }

  Future<void> _previewHistory(_View page) async {
    final list = await _local.history(page.route, page.lane, page.workspace);
    if (!_owns(page) ||
        page.historyRead ||
        list.isEmpty ||
        _history.isNotEmpty) {
      return;
    }
    _history = list;
    _historyCached = true;
    _changed();
  }

  Future<void> _previewThread(_View page, {bool runningHint = false}) async {
    final scope = page.scope;
    final preview = await _local.thread(scope);
    if (preview == null || preview.items.isEmpty || !_owns(page)) return;
    // A pre-v5 preview can stop at the user's prompt. Let the complete
    // local read win, retaining the old preview only as an offline fallback.
    if (page.lane != Lane.asta &&
        (preview.legacy || (runningHint && !preview.active))) {
      await page.archive.read;
      if (!page.offline) return;
    }
    if (!_owns(page) ||
        page.archive.base != null ||
        (!page.loading && !page.offline) ||
        page.started ||
        page.scope != scope) {
      return;
    }
    page.cached = true;
    page.refreshing = page.loading;
    page.loading = false;
    page.items = preview.items;
    if (page.title.isEmpty) page.title = preview.title;
    if (preview.model != null && page.models.isEmpty) {
      page.models = [preview.model!];
      page.settings = {'model_key': preview.model!.key};
    }
    _changed();
  }

  void _rememberThread(_View page) {
    if (!_owns(page) || page.id == null) return;
    _saveHistory(page, force: page.taskId == null || page.lane == Lane.asta);
    if (page.taskId == null || page.lane == Lane.asta) _rememberPreview(page);
  }

  void _rememberPreview(_View page) {
    if (page.leaf != null || page.cached || !page.started) return;
    final active = page.taskId != null && page.lane != Lane.asta;
    final preview = (
      page.archive.stamp,
      page.archive.opened,
      page.title,
      page.settings['model_key'],
      page.models,
      active ? page.archive.displayRevision : null,
    );
    if (page.lane != Lane.asta && page.archive.preview == preview) return;
    page.archive.preview = preview;
    _local.rememberThread(
      page.scope,
      page.title,
      page.lane == Lane.asta
          ? page.items
                .where((m) => !page.pending.any((a) => a.id == m.messageId))
                .toList()
          : previewItems(
              active ? page.items : page.committed,
              active: active,
              includeProgress: active,
            ),
      optional(page.settings['model_key']),
      page.models,
      opened: page.archive.opened,
      active: active,
    );
  }

  void _remember(_View page) {
    if (_owns(page)) {
      _local.select(page.route, page.scope);
      _journal.visit(page.lane.name, page.route, page.id, _workspace);
    }
  }

  Future<void> _prepare(_View page) async {
    final selected = page.draftModelSelected
        ? _draftModes(page.settings)
        : const <String, dynamic>{};
    if (page.lane == Lane.agent && page.workspace == null) {
      throw FormatException(
        local('请先在电脑添加工作区', 'Add a workspace on your computer first.'),
      );
    }
    final ws = page.workspace;
    // The model catalogue and scoped view are independent Host reads.
    final result = await Future.wait([
      if (page.lane == Lane.agent)
        remote.get(
          '/api/workspace-view?workspace_id=${pathPart(ws!)}',
          workspace: ws,
        )
      else if (page.lane == Lane.chat)
        remote.get('/api/chat/settings'),
      if (_catalog.isEmpty) remote.get('/api/v1/models', workspace: ws),
    ]);
    if (!_owns(page)) return;
    if (_catalog.isEmpty) _catalog = result.last;
    if (page.lane == Lane.agent) {
      final identity = row(result.first['data']);
      if (row(identity['workspace'])['workspace_id'] != ws) {
        throw FormatException(local('工作区身份不匹配', 'Workspace mismatch'));
      }
      if (page.id == null) {
        final defaults = await _agentDefaults(page);
        if (!_owns(page)) return;
        page.settings = {
          ...defaults,
          if (page.controls.draftChanged) ..._draftControls(page.settings),
        };
      }
    }
    if (page.lane == Lane.chat) {
      final chat = row(result.first['data']);
      setDisplayPreferences(row(chat['personalization']));
      page.settings = _chatDefaults(chat);
      page.models = parseModels(_catalog['items'], chat: chat['models']);
    } else {
      page.models = parseModels(_catalog['items']);
    }
    if (selected.isNotEmpty) page.settings = {...page.settings, ...selected};
    _ensureDraftModel(page);
  }

  Future<void> refresh() => _refresh();

  Future<void> _refresh({bool resume = false}) async {
    final page = _page;
    if (_disposed ||
        page.loading ||
        page.sending ||
        page.saving ||
        page.refreshing) {
      return;
    }
    page.refreshing = true;
    _changed();
    try {
      if (!_owns(page)) return;
      if (!page.started) {
        unawaited(_readCatalog().catchError((Object _) {}));
        await _navigate(
          page.lane,
          workspace: _workspace,
          id: page.id,
          retryConnection: true,
        );
        return;
      }
      // Refreshing the workspace directory never holds up the latest reply.
      unawaited(_readCatalog().catchError((Object _) {}));
      if (page.id != null) {
        await _snapshot(page);
      } else {
        // Returning from a photo picker must not discard the model or
        // reasoning level selected for the yet-unsent first message.
        if (!resume || page.offline) await _prepare(page);
        page.offline = false;
      }
      if (!_owns(page)) return;
      unawaited(refreshHistory());
      _planIndex(immediate: true);
    } catch (e) {
      if (_owns(page) &&
          page.id != null &&
          e is RemoteError &&
          e.status == 404) {
        _forgetHistory(page);
        _journal.forgetThread(page.route, page.id!);
        unawaited(refreshHistory());
      }
      _issue(page, e);
    } finally {
      if (_owns(page)) {
        page.refreshing = false;
        _changed();
        _planPoll(page);
      }
    }
  }

  Future<void> refreshHistory() => _readHistory(false);
  Future<void> loadMore() =>
      lane == Lane.asta ? loadOlderMessages() : _readHistory(true);
  Future<void> loadOlderMessages() => _older();
  List<ThreadInfo> searchLocal(String query) {
    final term = query.trim().toLowerCase();
    if (term.isEmpty) return history;
    return history
        .where(
          (item) =>
              item.title.toLowerCase().contains(term) ||
              item.preview.toLowerCase().contains(term),
        )
        .toList();
  }

  Future<List<ThreadInfo>> search(String query) => _search(query.trim());

  void setDraft(String text) => _journal.setDraft(_page.scope, text);

  // Preview only. Opening an attachment still uses the Host's scoped URL.
  Uint8List? sentPreview(String id, ChatFile file) {
    final key = file.uploadKey;
    if (key == null ||
        !(file.image || file.video) ||
        file.workspaceId != _page.workspace) {
      return null;
    }
    return _page.sentImages[(id, key)]?.target;
  }

  Future<Uint8List> download(ChatFile file) async {
    if (file.loadOriginal != null) return file.loadOriginal!();
    if (file.bytes != null) return file.bytes!;
    if (file.url == null) {
      throw FormatException(local('附件不可用', 'Attachment unavailable'));
    }
    return remote.bytes(file.url!, workspace: file.workspaceId);
  }

  Future<void> withAttachmentFile(
    ChatFile file,
    Future<void> Function(File) open,
  ) async {
    final page = _page;
    final scope = page.scope;
    if (file.url == null && file.bytes == null) {
      throw FormatException(local('附件不可用', 'Attachment unavailable'));
    }
    if (file.bytes == null && (cached || offline)) {
      throw FormatException(
        local('连接电脑后可下载附件', 'Reconnect to download attachments'),
      );
    }
    await _downloads.use(
      identity: '$scope/${file.workspaceId}/${file.url ?? file.name}',
      name: file.name,
      chunks: file.bytes != null
          ? Stream.fromFuture(download(file))
          : remote.fileChunks(file.url!, workspace: file.workspaceId),
      current: () =>
          _owns(page) &&
          page.scope == scope &&
          (!page.cached || file.bytes != null),
      open: open,
    );
  }

  Future<void> send(String text, {List<PickedFile> files = const []}) =>
      _send(text, files);
  Future<void> retry() => _retry();
  void discardFailed() => _discard();
  Future<void> stop() => _stop();
  Future<void> setModel(
    String model, {
    String? effort,
    bool thinking = true,
    bool? chatgptFastMode,
  }) => _setModel(model, effort, thinking, chatgptFastMode);
  Future<void> setSwarm(bool selected) => _setSwarm(selected);
  Future<void> setNetwork(bool enabled) => _setNetwork(enabled);
  Future<void> setAstaEnabled(bool enabled) => _setAstaEnabled(enabled);
  Future<void> respond(
    PendingAction action, {
    bool allow = false,
    String? answer,
    int? optionIndex,
    Map<String, String>? answers,
  }) => _respond(action, allow, answer ?? answers?[action.id], optionIndex);
  Future<void> rename(ThreadInfo thread, String title) =>
      _rename(thread, title.trim());
  Future<void> delete(ThreadInfo thread) => _delete(thread);
  Future<void> browse(String messageId) => _browse(messageId);
  Future<void> regenerate(ChatItem item) => _regenerate(item);
  Future<void> edit(ChatItem item, String text, {bool resend = false}) =>
      _edit(item, text, resend);

  void setActive(bool active) {
    if (_disposed || _active == active) return;
    _active = active;
    _timer?.cancel();
    _indexTimer?.cancel();
    _indexRequest++;
    if (!active) {
      _saveHistory(_page, force: true);
      unawaited(_journal.flush());
    } else {
      unawaited(_refreshPins());
      final now = DateTime.now();
      if (!recentOpen(_page.archive.opened, now) && _page.id != null) {
        final old = _page;
        unawaited(
          _navigate(
            old.lane,
            workspace: _workspace,
            id: old.id,
            retryConnection: true,
          ),
        );
        _planIndex(immediate: true);
        return;
      }
      _page.archive.opened = now;
      _page.archive.dirty = true;
      _planIndex(immediate: true);
      if (!_page.loading && !sending) unawaited(_refresh(resume: true));
    }
  }

  /// Called on explicit logout or removal of this Host from the device.
  Future<void> clearLocalData() async {
    setActive(false);
    _outgoing.clear();
    await Future.wait([
      _local.clear(),
      _journal.clear(),
      _completions.clear(),
      _threads.clear(),
      _downloads.clear(),
    ]);
  }

  @override
  void dispose() {
    _saveHistory(_page, force: true);
    _threads.dispose();
    _disposed = true;
    _searchDelay?.cancel();
    _outgoing.clear();
    _timer?.cancel();
    _indexTimer?.cancel();
    unawaited(_journal.flush());
    super.dispose();
  }
}
