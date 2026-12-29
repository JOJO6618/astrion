part of 'conversations.dart';

/// Host names are also the keys in a first submission's conversation_settings.
enum ConversationMode {
  work('work_mode', 'work-mode', ['plan', 'ask', 'execute']),
  permission('permission_mode', 'permission-mode', [
    'readonly',
    'approval',
    'auto_approval',
    'unrestricted',
  ]),
  execution('execution_mode', 'execution-mode', ['sandbox', 'direct']),
  network('network_permission', 'network-permission', [
    'none',
    'restricted',
    'full',
  ]);

  const ConversationMode(this.key, this.route, this.options);
  final String key, route;
  final List<String> options;
}

Row _draftControls(Row settings) => {
  for (final key in [
    ...ConversationMode.values.map((m) => m.key),
    'restore_modes',
  ])
    if (settings.containsKey(key)) key: settings[key],
};

class _ControlState {
  bool direct = false, network = false, draftChanged = false;
  bool compressing = false;
  int? used, limit;
  int baseline = 0;
  Row queued = const {};
  TokenTotals totals = const TokenTotals();

  void capabilities(Row data) {
    direct = data['execution_mode_enabled'] == true;
    network = data['network_permission_enabled'] == true;
  }

  void tokens(Row data) {
    final current = data['current_context_tokens'];
    if (current is int && current >= 0) used = current;
    final overhead = data['context_baseline_tokens'];
    if (overhead is int && overhead >= 0) baseline = overhead;
    totals = totals.merge(data);
  }

  void apply(Row view, Row doc, Row meta, Row state, bool chat) {
    capabilities(meta);
    queued = row(meta['pending_runtime_modes']);
    final source = chat ? meta : view;
    tokens(chat ? row(doc['token_statistics']) : view);
    final saved = number(source['compress_limit_tokens']);
    limit = saved >= 1000 && saved <= 2000000 ? saved : null;
    compressing =
        state['compressing'] == true ||
        row(state['compression'])['in_progress'] == true ||
        row(view['compression'])['in_progress'] == true;
  }
}

class _ContextPreferences {
  bool auto = true, adaptive = false, warningDismissed = false;
  int agent = 250000, chat = 250000;
  bool quotaEnabled = true, cny = false;
  String quotaSource = 'auto';

  Object get state => (
    auto,
    adaptive,
    agent,
    chat,
    warningDismissed,
    quotaEnabled,
    quotaSource,
    cny,
  );

  bool update(Row data) {
    final before = state;
    if (data.containsKey('subscription_quota_enabled')) {
      quotaEnabled = data['subscription_quota_enabled'] != false;
    }
    quotaSource = str(data['subscription_quota_source'], quotaSource);
    if (data.containsKey('display_currency')) {
      cny = data['display_currency'] == 'CNY';
    }
    if (data.containsKey('auto_deep_compress_enabled')) {
      auto = data['auto_deep_compress_enabled'] != false;
    }
    if (data.containsKey('adaptive_compress_enabled')) {
      adaptive = data['adaptive_compress_enabled'] == true;
    }
    if (data.containsKey('full_access_warning_dismissed')) {
      warningDismissed = data['full_access_warning_dismissed'] == true;
    }
    int limit(String key, int old) {
      if (!data.containsKey(key)) return old;
      final n = number(data[key]);
      return n >= 1000 && n <= 2000000 ? n : 250000;
    }

    agent = limit('deep_compress_trigger_tokens', agent);
    chat = limit('chat_deep_compress_trigger_tokens', chat);
    return before != state;
  }
}

/// A draft is local until first send. Only apply these transitions to unsent
/// pages. The Host owns restoration and queued changes on existing threads.
Row _switchDraft(Row settings, ConversationMode mode, String value) {
  final next = {...settings};
  final restore = {...row(settings['restore_modes'])};
  final permission = settings['permission_mode'];
  final execution = settings['execution_mode'];
  switch (mode) {
    case ConversationMode.work:
      if (value == 'plan') {
        restore['pre_plan_permission_mode'] = permission;
        restore['pre_plan_execution_mode'] = execution;
        next['permission_mode'] = 'readonly';
        next['execution_mode'] = 'sandbox';
      } else if (settings['work_mode'] == 'plan') {
        final prior = restore.remove('pre_plan_permission_mode');
        next['permission_mode'] =
            ConversationMode.permission.options.contains(prior)
            ? prior
            : 'readonly';
        final env = restore.remove('pre_plan_execution_mode');
        next['execution_mode'] =
            next['permission_mode'] != 'readonly' && env == 'direct'
            ? 'direct'
            : 'sandbox';
      }
    case ConversationMode.permission:
      if (value == 'readonly') {
        restore['pre_readonly_execution_mode'] = execution;
        next['execution_mode'] = 'sandbox';
      } else if (permission == 'readonly') {
        next['execution_mode'] =
            restore.remove('pre_readonly_execution_mode') == 'direct'
            ? 'direct'
            : 'sandbox';
      }
    case ConversationMode.execution:
    case ConversationMode.network:
      break;
  }
  next[mode.key] = value;
  next['restore_modes'] = restore;
  return next;
}

extension ConversationControls on Conversations {
  String? modeValue(ConversationMode mode) =>
      optional(_page.settings[mode.key]);
  String? queuedMode(ConversationMode mode) =>
      optional(_page.controls.queued[mode.key]);
  bool get controlsBusy => modelBusy || failedSubmission;
  bool get warnFullAccess => !_contextPrefs.warningDismissed;
  bool get directAvailable => _page.controls.direct;
  bool get networkAvailable => _page.controls.network;
  bool get planLocked => modeValue(ConversationMode.work) == 'plan';
  bool get sandboxLocked =>
      planLocked ||
      modeValue(ConversationMode.permission) == 'readonly' ||
      queuedMode(ConversationMode.permission) == 'readonly';

  bool canSetMode(ConversationMode mode, String value) {
    if (lane != Lane.agent ||
        controlsBusy ||
        !mode.options.contains(value) ||
        modeValue(mode) == null ||
        value == (queuedMode(mode) ?? modeValue(mode))) {
      return false;
    }
    return switch (mode) {
      ConversationMode.work => !running,
      ConversationMode.permission => !planLocked,
      ConversationMode.execution =>
        !sandboxLocked && (value == 'sandbox' || directAvailable),
      ConversationMode.network => networkAvailable,
    };
  }

  Future<void> setMode(
    ConversationMode mode,
    String value, {
    bool rememberWarning = false,
  }) async {
    if (!canSetMode(mode, value)) return;
    await _change((page) async {
      final id = page.id;
      if (id == null) {
        page.settings = _switchDraft(page.settings, mode, value);
        page.controls.draftChanged = true;
      } else {
        final answer = await remote.post('/api/${mode.route}', {
          'workspace_id': page.workspace,
          'conversation_id': id,
          'mode': value,
        }, workspace: page.workspace);
        _checkModelWrite(answer);
        if (answer['success'] != true ||
            (answer['conversation_id'] != null &&
                threadId(answer['conversation_id']) != id)) {
          throw FormatException(
            local('未确认模式变更', 'Mode change was not confirmed'),
          );
        }
      }
      if (rememberWarning &&
          mode == ConversationMode.execution &&
          value == 'direct' &&
          _owns(page)) {
        final result = await remote.post('/api/personalization', {
          'full_access_warning_dismissed': true,
        });
        _checkModelWrite(result);
        if (_owns(page)) _contextPrefs.warningDismissed = true;
      }
    }, sync: true);
  }

  int? get contextUsed => _page.controls.used;
  bool get compressing => _page.controls.compressing;
  bool get autoCompress => lane == Lane.chat || _contextPrefs.auto;
  int get contextThreshold =>
      _page.controls.limit ??
      (lane == Lane.chat ? _contextPrefs.chat : _contextPrefs.agent);
  int get contextOverhead =>
      lane == Lane.agent && autoCompress && _contextPrefs.adaptive
      ? _page.controls.baseline
      : 0;
  int? get contextCapacity {
    if (autoCompress) return contextThreshold + contextOverhead;
    final profile = rows(
      _catalog['items'],
    ).where((m) => str(m['key'], str(m['model_key'])) == model).firstOrNull;
    if (profile == null) return null;
    final window = number(profile['context_window']);
    final input = number(profile['max_input_tokens']);
    if (window <= 0) return input > 0 ? input : null;
    return input > 0 && input < window ? input : window;
  }

  double? get contextRatio {
    final limit = contextCapacity, used = contextUsed;
    return limit == null || used == null
        ? null
        : (used / limit).clamp(0.0, 1.0);
  }

  bool get canSetThreshold =>
      !controlsBusy && !running && conversationId != null && lane != Lane.asta;
  bool get canCompress =>
      !controlsBusy &&
      !compressing &&
      conversationId != null &&
      lane == Lane.agent &&
      messages.isNotEmpty;

  Future<void> setContextThreshold(int? tokens) async {
    if (!canSetThreshold ||
        (tokens != null && (tokens < 1000 || tokens > 2000000))) {
      return;
    }
    await _change((page) async {
      final id = page.id!;
      final chat = page.lane == Lane.chat;
      final reply = await remote.post(
        chat
            ? '/api/chat/conversations/${pathPart(id)}/compress-limit'
            : '/api/conversation/compress-limit',
        {
          'tokens': tokens,
          if (!chat) ...{'workspace_id': page.workspace, 'conversation_id': id},
        },
        workspace: page.workspace,
      );
      _checkModelWrite(reply);
      if (row(reply['data'])['compress_limit_tokens'] is! int) {
        throw FormatException(
          local('未确认压缩阈值', 'Compression limit was not confirmed'),
        );
      }
    }, sync: true);
  }

  Future<void> compressConversation() async {
    if (!canCompress) return;
    await _change((page) async {
      final reply = await remote.post(
        '/api/conversations/${pathPart(page.id!)}/compress',
        {},
        workspace: page.workspace,
      );
      _checkModelWrite(reply);
      final accepted = row(reply['data']);
      if (optional(accepted['task_id']) == null ||
          threadId(accepted['conversation_id']) != page.id ||
          accepted['workspace_id'] != page.workspace) {
        throw FormatException(
          local('未确认压缩任务', 'Compression request was not confirmed'),
        );
      }
      if (_owns(page)) _planIndex(immediate: true);
    }, sync: true);
  }
}
