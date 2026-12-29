part of 'conversations.dart';

// Keep only a token, never the view or its potentially large transcript.
final _owners = Expando<Object>();

void _bindRows(_View page, Iterable<Object> rows) {
  for (final row in rows) {
    _owners[row] = page.owner;
  }
}

extension _Commands on Conversations {
  // Match the desktop's visibleHandoffs. A tag in Markdown is never, on its
  // own, authorization to create an Agent conversation.
  List<ChatItem> _handoffs(_View page) {
    final tree = page.tree;
    if (page.lane != Lane.chat ||
        tree == null ||
        page.leaf != null ||
        page.cached ||
        page.offline ||
        page.taskId != null) {
      return const [];
    }
    final chat = row(row(tree.document['metadata'])['chat']);
    final entries = row(chat['handoffs']);
    if (entries.isEmpty) return const [];
    final visible = tree.path(null).map((m) => m['message_id']).toSet();
    final states =
        entries.values
            .whereType<Row>()
            .where(
              (s) =>
                  s['present'] != false &&
                  visible.contains(s['message_id']) &&
                  s['leaf_id'] == tree.latest &&
                  optional(s['id']) != null &&
                  const {
                    'pending',
                    'selecting',
                    'preparing',
                    'failed',
                  }.contains(s['status']),
            )
            .toList()
          ..sort(
            (a, b) => number(a['sequence']).compareTo(number(b['sequence'])),
          );
    return [
      for (final s in states)
        ChatItem(
          id: 'handoff:${s['id']}',
          role: 'handoff',
          text: str(s['reason']),
          messageId: str(s['message_id']),
          category: str(s['status']),
          label: str(s['error']),
          streaming: page.saving,
        ),
    ];
  }

  Future<void> _decideHandoff(ChatItem item, bool accept) async {
    if (_page.id == null ||
        _page.saving ||
        _page.sending ||
        !_handoffs(
          _page,
        ).any((s) => s.id == item.id && s.messageId == item.messageId)) {
      return;
    }
    await _change((page) async {
      final id = item.id.substring('handoff:'.length);
      final route = '/api/chat/conversations/${pathPart(page.id!)}/handoff';
      Future<Row> read() async =>
          row((await remote.get('$route?handoff_id=${pathPart(id)}'))['data']);
      var result = item.category == 'preparing'
          ? await read()
          : row(
              (await remote.post(route, {
                'handoff_id': id,
                'operation_id': uuid(),
                'decision': accept ? 'accept' : 'decline',
              }))['data'],
            );
      while (_owns(page) &&
          _active &&
          result['id'] == id &&
          result['status'] == 'preparing') {
        await Future<void>.delayed(const Duration(seconds: 1));
        if (!_owns(page) || !_active) return;
        result = await read();
      }
      if (!_owns(page) || result['id'] != id) return;
      final workspace = optional(result['workspace_id']);
      final conversation = optional(result['agent_conversation_id']);
      if (accept &&
          result['status'] == 'completed' &&
          workspace != null &&
          conversation != null) {
        await _readCatalog();
        if (_owns(page) && workspaces.any((w) => w.id == workspace)) {
          await _navigate(
            Lane.agent,
            workspace: workspace,
            id: threadId(conversation),
          );
        }
      }
    }, sync: true);
  }

  Future<void> _change(
    Future<void> Function(_View page) fn, {
    bool sync = false,
  }) async {
    final page = _page;
    if (page.saving ||
        page.sending ||
        page.loading ||
        page.cached ||
        !page.started ||
        _disposed) {
      return;
    }
    _timer?.cancel();
    page.request++;
    page.saving = true;
    page.error = null;
    _changed();
    try {
      await fn(page);
      if (_owns(page) && sync && page.id != null) await _snapshot(page);
    } catch (e) {
      _issue(page, e);
      if (sync && _owns(page) && page.id != null) page.rebase = true;
    } finally {
      if (_owns(page)) {
        page.saving = false;
        _changed();
        _planPoll(page, now: true);
      }
    }
  }

  Future<void> _stop() async {
    if (!canStop) return;
    await _change((page) async {
      final route = page.lane == Lane.agent ? '/api/tasks' : '/api/chat/tasks';
      page.stopping = true;
      _changed();
      try {
        await remote.post(
          '$route/${pathPart(page.taskId!)}/cancel',
          {},
          workspace: page.workspace,
        );
      } catch (_) {
        page.stopping = false;
        rethrow;
      }
    }, sync: true);
  }

  Future<void> _respond(
    PendingAction action,
    bool allow,
    String? answer,
    int? optionIndex,
  ) async {
    if ((optionIndex != null &&
            (optionIndex < -1 || optionIndex >= action.options.length)) ||
        _owners[action] != _page.owner ||
        !pending.any(
          (item) =>
              item.id == action.id &&
              item.kind == action.kind &&
              item.stamp == action.stamp &&
              item.detail == action.detail &&
              item.title == action.title &&
              item.taskId == action.taskId &&
              item.workspaceId == action.workspaceId &&
              listEquals(item.options, action.options) &&
              listEquals(item.optionIds, action.optionIds),
        ) ||
        (action.kind != 'asta' && action.taskId != taskId) ||
        action.workspaceId != _page.workspace) {
      _page.error = local(
        '请求已更新，请重新查看后确认',
        'The request changed. Review it again.',
      );
      _changed();
      return;
    }
    await _change((page) async {
      final id = pathPart(action.id);
      switch (action.kind) {
        case 'tool':
          await remote.post('/api/tool-approvals/$id/decision', {
            'decision': allow ? 'approved' : 'rejected',
          }, workspace: page.workspace);
        case 'plan':
          await remote.post('/api/plan-approvals/$id/answer', {
            'approved': allow,
            'comment': answer?.trim() ?? '',
          }, workspace: page.workspace);
        case 'question':
          // Older callers supply only a label. The card sends a selection and
          // independent comment; -1 means explicitly free text, even if identical.
          final selected = optionIndex ?? action.options.indexOf(answer ?? '');
          final hasOption = selected >= 0 && selected < action.optionIds.length;
          final comment = answer?.trim() ?? '';
          if (selected >= 0 &&
              (!hasOption || action.optionIds[selected].isEmpty)) {
            throw FormatException(local('选项已失效', 'Option unavailable'));
          }
          await remote.post('/api/user-questions/$id/answer', {
            if (hasOption) 'selected_option_id': action.optionIds[selected],
            'text': hasOption && optionIndex == null ? '' : comment,
            'dismissed': !hasOption && (answer?.trim().isEmpty ?? true),
          }, workspace: page.workspace);
        case 'asta':
          final option = optionIndex ?? action.options.indexOf(answer ?? '');
          if (option < 0) {
            throw FormatException(local('请选择一项', 'Select an option.'));
          }
          await remote.post('/api/asta/cards/$id/answer', {'option': option});
        default:
          return;
      }
      _planIndex(immediate: true);
    }, sync: true);
  }

  Future<void> _setModel(
    String value,
    String? effort,
    bool thinking,
    bool? chatgptFastMode,
  ) async {
    final choice = models.where((m) => m.key == value).firstOrNull;
    if (choice == null || running || modelBusy) return;
    final reason = choice.thinkingOnly || (choice.canThink && thinking);
    final level = choice.hasEffort && choice.efforts.contains(effort)
        ? effort
        : null;
    final update = <String, dynamic>{
      if (choice.key != model) 'model_key': choice.key,
      if (lane != Lane.asta) ...{
        if (reason != this.thinking) 'thinking_mode': reason,
        if (level != this.effort) 'reasoning_effort': level,
        if (choice.fastAvailable &&
            chatgptFastMode != null &&
            chatgptFastMode != this.chatgptFastMode)
          'chatgpt_fast_mode': chatgptFastMode,
      },
    };
    if (update.isEmpty) return;
    await _change((page) async {
      final id = page.id;
      if (page.lane == Lane.asta) {
        _checkModelWrite(
          await remote.request(
            'PATCH',
            '/api/asta',
            data: {'model': choice.key},
          ),
        );
        // Asta settings exist before the first conversation. Its ID can be
        // null, in which case the usual post-update sync skips the snapshot.
        if (_owns(page)) await _snapshot(page);
      } else if (id == null) {
        page.draftModelSelected = true;
        page.settings = {
          ...page.settings,
          ...update,
          if (page.lane == Lane.agent) 'run_mode': reason ? 'thinking' : 'fast',
        };
      } else if (page.lane == Lane.chat) {
        _checkModelWrite(
          await remote.request(
            'PATCH',
            '/api/chat/conversations/${pathPart(id)}/settings',
            data: update,
          ),
        );
      } else {
        final scope = {'conversation_id': id, 'workspace_id': page.workspace};
        // Agent exposes separate setters. Do not rewrite unrelated fields when
        // toggling Fast or changing the model. Re-read the authoritative view.
        for (final entry in update.entries) {
          if (!_owns(page)) return;
          final (path, key) = switch (entry.key) {
            'model_key' => ('/api/model', 'model_key'),
            'thinking_mode' => ('/api/thinking-mode', 'thinking_mode'),
            'reasoning_effort' => ('/api/reasoning-effort', 'effort'),
            'chatgpt_fast_mode' => ('/api/chatgpt-fast-mode', 'enabled'),
            _ => throw StateError('Unexpected model preference'),
          };
          _checkModelWrite(
            await remote.post(path, {
              ...scope,
              key: entry.value,
            }, workspace: page.workspace),
          );
        }
      }
    }, sync: lane != Lane.asta);
  }

  Future<void> _setSwarm(bool selected) async {
    if (lane != Lane.agent || modelBusy || selected == swarm) return;
    // Swarm is allowed even on an active task. The Host keeps the selected
    // value separate from the value effective for the current model turn.
    await _change((page) async {
      final id = page.id;
      if (id == null) {
        page.draftModelSelected = true;
        page.settings = {...page.settings, 'ultra_selected': selected};
        return;
      }
      _checkModelWrite(
        await remote.request(
          'PUT',
          '/api/conversations/${pathPart(id)}/ultra',
          data: {'ultra_selected': selected},
          workspace: page.workspace,
        ),
      );
    }, sync: true);
  }

  void _checkModelWrite(Row response) {
    if (response['success'] == false) {
      throw RemoteError(
        400,
        str(
          response['error'],
          str(response['message'], local('设置保存失败', 'Unable to save settings')),
        ),
      );
    }
  }

  Future<void> _setNetwork(bool enabled) async {
    if (lane != Lane.chat || running) return;
    await _change((page) async {
      if (page.id == null) {
        page.settings['network_enabled'] = enabled;
      } else {
        await remote.post(
          '/api/chat/conversations/${pathPart(page.id!)}/network',
          {'enabled': enabled, 'operation_id': uuid()},
        );
      }
    }, sync: true);
  }

  Future<void> _setAstaEnabled(bool enabled) async {
    if (lane != Lane.asta) return;
    await _change((page) async {
      await remote.request('PATCH', '/api/asta', data: {'enabled': enabled});
    }, sync: true);
  }

  Future<void> _rename(ThreadInfo item, String title) async {
    if (!_validRoute(item) ||
        item.lane != Lane.chat ||
        title.isEmpty ||
        title.length > 200) {
      return;
    }
    await _change((page) async {
      await remote.request(
        'PATCH',
        '/api/chat/conversations/${pathPart(item.id)}/title',
        data: {'title': title},
      );
      _mutateThread(item, title: title);
      if (!_owns(page)) return;
      if (item.lane == page.lane && page.id == item.id) {
        page.title = title;
        _rememberThread(page);
      }
      if (page.lane == item.lane) await refreshHistory();
    });
  }

  Future<void> _delete(ThreadInfo item) async {
    if (!_validRoute(item) ||
        item.lane == Lane.asta ||
        item.id.isEmpty ||
        item.lane == Lane.agent && item.workspaceId == null) {
      return;
    }
    await _change((page) async {
      final route = item.lane == Lane.agent
          ? '/api/conversations'
          : '/api/chat/conversations';
      await remote.request(
        'DELETE',
        '$route/${pathPart(item.id)}',
        workspace: item.workspaceId,
      );
      final deleted = _View(item.lane, item.workspaceId, item.id);
      _outgoing.remove(deleted.scope);
      _forgetHistory(_page.scope == deleted.scope ? _page : deleted);
      _journal.forgetThread(deleted.route, item.id);
      _journal.setDraft(deleted.scope, '');
      unawaited(_journal.checkpoint(deleted.scope, null));
      _mutateThread(item);
      if (!_owns(page)) return;
      if (deleted.scope == page.scope) {
        await newThread();
      } else if (deleted.route == page.route) {
        await refreshHistory();
      }
      _planIndex(immediate: true);
    });
  }

  Future<void> _browse(String id) async {
    final page = _page;
    final tree = page.tree;
    if (tree == null ||
        !tree.nodes.containsKey(id) ||
        running ||
        page.sending ||
        page.saving ||
        page.loading) {
      return;
    }
    final leaf = tree.descend(id);
    final branch = tree.path(leaf);
    page.leaf = leaf == tree.latest ? null : leaf;
    page.committedContext = null;
    page.committed = historyItems(
      history: branch,
      lane: page.lane,
      conversation: page.id,
      aliases: page.aliases,
      tree: tree,
      reuse: page.reuse,
    );
    page.items = page.committed;
    _bindRows(page, page.committed);
    _changed();
  }

  bool _current(ChatItem item) {
    final valid =
        _owners[item] == _page.owner &&
        _page.committed.any(
          (m) =>
              m.id == item.id &&
              m.role == item.role &&
              m.messageId == item.messageId &&
              m.text == item.text &&
              m.canRegenerate == item.canRegenerate &&
              m.version == item.version &&
              listEquals(m.versions, item.versions),
        );
    if (!valid) {
      _page.error = local('消息已更新，请重新打开', 'The message changed. Open it again.');
      _changed();
    }
    return valid;
  }

  Future<void> _regenerate(ChatItem item) async {
    final turn = _page.tree?.turn(item.messageId ?? '');
    if (turn == null || !item.canRegenerate || !_current(item)) return;
    await _send(
      '',
      const [],
      extra: {'regenerate_turn_id': turn, 'parent_id': null},
    );
  }

  Future<void> _edit(ChatItem item, String text, bool resend) async {
    final mid = item.messageId;
    if (lane != Lane.chat ||
        mid == null ||
        running ||
        !_current(item) ||
        !const {'user', 'assistant'}.contains(item.role) ||
        text.trim().isEmpty) {
      return;
    }
    if (resend && item.role == 'user') {
      await _send(text, const [], extra: {'edit_message_id': mid});
    } else {
      await _change((page) async {
        await remote
            .post('/api/chat/conversations/${pathPart(page.id!)}/edit', {
              'operation_id': uuid(),
              'message_id': mid,
              'content': text,
              'revision': page.tree?.revision,
            });
      }, sync: true);
    }
  }
}
