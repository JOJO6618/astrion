part of 'conversations.dart';

// Refreshing the provider catalogue must not replace a conversation's choices
// with account defaults or erase edits on a still-unsent first message.
Row _draftModes(Row settings) => {
  for (final key in const [
    'model_key',
    'thinking_mode',
    'run_mode',
    'reasoning_effort',
    'chatgpt_fast_mode',
    'ultra_selected',
  ])
    if (settings.containsKey(key)) key: settings[key],
};

extension _ModelSettings on Conversations {
  Future<Row> _agentDefaults(_View page) async {
    final result = await remote.post('/api/new-conversation/settings', {
      'workspace_id': page.workspace,
      if (page.previousConversation != null)
        'previous_conversation_id': page.previousConversation,
    }, workspace: page.workspace);
    final data = row(result['data']);
    if (_owns(page) && page.id == null) page.controls.capabilities(data);
    return row(data['settings']);
  }

  Row _chatDefaults(Row chat) {
    final prefs = row(chat['settings']);
    return {
      'model_key': prefs['chat_default_model'],
      'thinking_mode': prefs['chat_default_thinking_mode'] ?? true,
      'reasoning_effort': prefs['chat_default_reasoning_effort'],
      'network_enabled': prefs['chat_network_enabled'] ?? true,
      'chatgpt_fast_mode': _lastChatFastMode,
    };
  }

  void _ensureDraftModel(_View page) {
    if (!_owns(page) || page.id != null || page.lane == Lane.asta) return;
    final offered = models;
    final key = optional(page.settings['model_key']);
    final selected = offered.where((m) => m.key == key).firstOrNull;
    // Keep unknown, saved model identities intact if a provider is offline.
    if (selected == null && key != null && !_hiddenModels.contains(key)) return;
    final choice = selected ?? offered.firstOrNull;
    if (choice == null) {
      if (key != null) page.settings = {...page.settings, 'model_key': null};
      return;
    }
    final reason =
        choice.thinkingOnly ||
        (choice.canThink &&
            (page.settings['thinking_mode'] ??
                    page.settings['run_mode'] != 'fast') ==
                true);
    final effort = optional(page.settings['reasoning_effort']);
    page.settings = {
      ...page.settings,
      'model_key': choice.key,
      'thinking_mode': reason,
      if (page.lane == Lane.agent) 'run_mode': reason ? 'thinking' : 'fast',
      'reasoning_effort': choice.efforts.contains(effort) ? effort : null,
    };
  }

  Future<void> _refreshModels() async {
    if (_disposed) return;
    final page = _page;
    final ticket = ++_modelRefresh;
    bool current() => _owns(page) && ticket == _modelRefresh;
    try {
      final results = await Future.wait([
        remote.get('/api/v1/models', workspace: page.workspace),
        remote.get('/api/chat/settings'),
        if (page.lane == Lane.agent &&
            page.workspace != null &&
            page.id == null &&
            !page.draftModelSelected)
          _agentDefaults(page),
      ]);
      if (!current()) return;
      final chat = row(results[1]['data']);
      if (results.first['items'] is! List || results[1]['success'] == false) {
        throw FormatException(local('无法加载模型', 'Could not load models'));
      }
      _catalog = results.first;
      page.models = parseModels(
        _catalog['items'],
        chat: page.lane == Lane.chat ? chat['models'] : null,
      );
      if (page.id == null && !page.draftModelSelected && !page.sending) {
        final defaults = page.lane == Lane.chat
            ? _chatDefaults(chat)
            : results.length > 2
            ? results.last
            : const <String, dynamic>{};
        page.settings = {...page.settings, ..._draftModes(defaults)};
      }
      final preferences = row(chat['personalization']);
      if (preferences.isNotEmpty) {
        setDisplayPreferences(preferences);
      } else {
        await refreshDisplayPreferences();
        if (!current()) return;
      }
      _ensureDraftModel(page);
      _changed();
    } catch (error) {
      if (!current()) return;
      _issue(page, error);
      _changed();
    }
  }
}
