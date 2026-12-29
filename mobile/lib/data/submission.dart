part of 'conversations.dart';

/// Queue acceptance and durable delivery are two distinct Host events.
/// Current Hosts generate a new message id at consumption and return only
/// the queue length at enqueue. Match *new* guidance, once, in arrival order.
/// Never use text to identify normal user messages or to replay a request.
class _FollowUps {
  _FollowUps(this.task, List<ChatItem> committed)
    : seen = {
        for (final m in committed)
          if (m.source == 'guidance' && m.messageId != null) m.messageId!,
      };

  final String task;
  final Set<String> seen;
  final pending = <ChatItem>[];

  void reconcile(List<Row> history, Map<String, String> aliases) {
    for (final row in history) {
      if (pending.isEmpty) return;
      if (row['role'] != 'user' || messageSource(row) != 'guidance') continue;
      final id = optional(row['message_id']) ?? optional(row['id']);
      if (id == null || !seen.add(id)) continue;
      final meta = row['metadata'];
      final text = str(
        meta is Map ? meta['runtime_guidance_original'] : null,
        str(row['content']),
      );
      final first = pending.first;
      if (text != first.text &&
          !(first.text.trim().isEmpty &&
              first.files.isNotEmpty &&
              text == '请查看本次附带的附件。')) {
        continue;
      }
      aliases[id] = pending.removeAt(0).id;
    }
  }
}

/// The same UUID and immutable wire request survive retries. A confirmed task
/// can only be reattached. A POST without a Host idempotency key must never
/// be replayed automatically or on a blind retry after a lost response.
class _Submission {
  _Submission(this.text, this.files, this.operation, this.initial, this.extra);

  final String text;
  final List<PickedFile> files;
  final String operation;
  final String initial;
  final Row extra;
  DateTime? astaSentAt;
  Row? modelSettings;
  final List<Object> uploads = [];
  Row? body;
  String? endpoint;
  String? acceptedId;
  String? acceptedTask;
  bool retryable = true;
  bool failed = false;
  bool transmitting = false;
  bool guidance = false;
  bool get hasBubble => !extra.containsKey('regenerate_turn_id');
  ChatItem get bubble => ChatItem(
    id: 'user:$operation',
    role: 'user',
    source: guidance ? 'guidance' : 'user',
    startsWork: !guidance,
    text: text,
    time: astaSentAt,
    optimistic: !guidance || acceptedId == null,
    failed: failed,
    files: files.isNotEmpty
        ? [
            for (final f in files)
              ChatFile(name: f.name, mime: f.mime, bytes: f.bytes),
          ]
        : [
            for (final name in strings(body?['files']))
              ChatFile(name: name, mime: 'application/octet-stream'),
          ],
  );

  bool get safe =>
      body?['first_submission_id'] != null ||
      body?['message_id'] != null ||
      (body?['operation_id'] != null && body?['conversation_id'] != null);
  Row toRow() => {
    'body': body,
    if (safe) 'endpoint': endpoint,
    'operation': operation,
    if (guidance) 'guidance': true,
    'scope': initial,
    'accepted_id': acceptedId,
    'extra': extra,
  };

  static _Submission? restore(Row? data) {
    if (data == null) return null;
    final body = row(data['body']);
    if (body.isEmpty || optional(data['operation']) == null) return null;
    final op =
        _Submission(
            str(body['message']),
            const [],
            str(data['operation']),
            str(data['scope']),
            row(data['extra']),
          )
          ..body = body
          ..guidance = data['guidance'] == true
          ..endpoint = optional(data['endpoint'])
          ..acceptedId = optional(data['accepted_id'])
          ..failed = true;
    op.retryable = op.safe || op.acceptedId != null;
    return op;
  }
}

extension _Submitting on Conversations {
  Future<void> _send(
    String text,
    List<PickedFile> files, {
    Row extra = const {},
  }) async {
    final page = _page;
    if (!canSend || (text.trim().isEmpty && files.isEmpty && extra.isEmpty)) {
      return;
    }
    if (files.length > 9 || files.where((f) => f.video).length > 1) {
      page.error = local(
        '一次最多选择九个附件和一个视频',
        'Choose at most nine attachments and one video.',
      );
      _changed();
      return;
    }
    if (page.lane == Lane.chat && files.any((f) => !f.video && !f.image)) {
      page.error = local(
        'Chat 支持图片和视频，请在 Agent 中发送其他文件',
        'Use Agent for files other than photos or videos.',
      );
      _changed();
      return;
    }
    if (page.lane == Lane.agent &&
        files.any((f) => f.image) &&
        files.any((f) => f.video)) {
      page.error = local('请分开发送图片和视频', 'Send photos and videos separately.');
      _changed();
      return;
    }
    final op = _Submission(text, List.of(files), uuid(), page.scope, extra);
    // Group the local row before measuring the send flight. The receipt
    // replaces this temporary time with the Host's created_at.
    if (page.lane == Lane.asta) op.astaSentAt = DateTime.now();
    op.guidance = page.lane == Lane.agent && page.taskId != null;
    page.submission = op;
    await _deliver(page, op);
  }

  Future<void> _retry() async {
    final page = _page;
    final op = page.submission;
    if (op == null) {
      await refresh();
    } else if (canRetry) {
      await _deliver(page, op);
    } else if (!sending) {
      await _reconcile(page, op);
    }
  }

  void _discard() {
    final page = _page;
    final op = page.submission;
    if (op == null || page.sending) return;
    if (op.acceptedId == null && op.text.isNotEmpty && draft.isEmpty) {
      setDraft(op.text);
    }
    page.submission = null;
    page.error = null;
    _outgoing.remove(op.initial);
    unawaited(_journal.checkpoint(op.initial, null));
    _changed();
    if (op.acceptedId != null || !op.retryable) unawaited(refresh());
  }

  Future<Row> _upload(_View page, PickedFile file) async {
    if (page.lane != Lane.agent && (file.image || file.video)) {
      final result = await remote.upload(
        '/api/${page.lane.name}/media',
        file.name,
        file.bytes,
        file.mime,
        field: 'media',
      );
      final ref = row(result['data']);
      if (optional(ref['media_id']) == null) {
        throw FormatException(local('媒体上传失败', 'Media upload failed'));
      }
      return ref;
    }
    final ws = page.lane == Lane.asta
        ? optional(page.asta['file_workspace_id'])
        : page.workspace;
    if (ws == null) {
      throw FormatException(
        local('请先在电脑注册此工作区', 'Register this workspace first.'),
      );
    }
    final result = await remote.upload(
      '/api/upload',
      file.name,
      file.bytes,
      file.mime,
      workspace: ws,
      fields: {'filename': file.name},
    );
    final path = optional(result['path']);
    if (path == null) {
      throw FormatException(local('附件上传失败', 'Attachment upload failed'));
    }
    return {
      'path': path,
      'kind': file.video
          ? 'video'
          : file.image
          ? 'image'
          : 'file',
      'mime_type': file.mime,
    };
  }

  Future<void> _prepareSubmission(_View page, _Submission op) async {
    if (op.body != null) return;
    final chat = page.lane == Lane.chat;
    final agent = page.lane == Lane.agent;
    final ws = page.workspace;
    final guidance = agent && page.taskId != null;
    // Capture the choice on send, including retries during attachment upload.
    final config = {
      ...page.settings,
      ...(op.modelSettings ??= _draftModes(page.settings)),
    };
    if ((agent || chat) && !guidance && optional(config['model_key']) == null) {
      throw FormatException(
        local('请先在电脑配置可用模型', 'Configure a model on your computer.'),
      );
    }
    for (final file in op.files.skip(op.uploads.length)) {
      if (_outgoing[op.initial] != op) return;
      op.uploads.add(await _upload(page, file));
    }
    final media = op.uploads.cast<Row>();
    // Agent replaces upload paths with media URLs but keeps source_path.
    // Chat and Asta keep the upload media_id. Never match on display names.
    for (final (index, ref) in media.indexed) {
      final file = op.files[index];
      final key = optional(ref[agent ? 'path' : 'media_id']);
      if ((!file.image && !file.video) || key == null) continue;
      if (page.sentImages.length >= 32) {
        page.sentImages.remove(page.sentImages.keys.first);
      }
      page.sentImages[('user:${op.operation}', key)] = WeakReference(
        file.bytes,
      );
    }
    // Agent path uploads are workspace-relative, never user-approved host paths.
    final files = [
      for (final m in media)
        if (m['kind'] == 'file') m['path'],
    ];
    final common = {
      'conversation_id': page.id,
      'message': op.text,
      'images': [
        for (final m in media)
          if (m['kind'] == 'image') agent ? m['path'] : m,
      ],
      'videos': [
        for (final m in media)
          if (m['kind'] == 'video') agent ? m['path'] : m,
      ],
      if (files.isNotEmpty) 'files': files,
    };
    if (chat) {
      op.endpoint = '/api/chat/tasks';
      op.body = {
        ...common,
        'operation_id': op.operation,
        'parent_id': page.leaf ?? page.tree?.latest,
        'model_key': config['model_key'],
        'thinking_mode': config['thinking_mode'] == true,
        'settings': {
          'reasoning_effort': config['reasoning_effort'],
          'network_enabled': config['network_enabled'] != false,
          'chatgpt_fast_mode': config['chatgpt_fast_mode'] == true,
        },
        ...op.extra,
      };
    } else if (!agent) {
      op.endpoint = '/api/asta/messages';
      op.body = {
        ...common,
        'message_id': op.operation,
        if (files.isNotEmpty) 'host_files': files,
      };
    } else if (guidance) {
      op.endpoint = '/api/tasks/${pathPart(page.taskId!)}/runtime_guidance';
      op.body = {
        ...common,
        'media_paths_only': true,
        'ultra_selected': config['ultra_selected'] == true,
      };
    } else {
      op.endpoint = '/api/tasks';
      op.body = {
        ...common,
        'workspace_id': ws,
        'message_source': 'user',
        'ultra_selected': config['ultra_selected'] == true,
        if (page.id == null) ...{
          'first_submission_id': op.operation,
          'conversation_settings': {...config}..remove('ultra_selected'),
        } else ...{
          'model_key': config['model_key'],
          'thinking_mode': config['thinking_mode'],
          'run_mode': config['run_mode'],
        },
      };
    }
  }

  Future<void> _deliver(_View page, _Submission op) async {
    if (op.transmitting || _disposed) return;
    _outgoing[op.initial] = op;
    page.request++;
    _timer?.cancel();
    op.transmitting = true;
    page.error = null;
    op.failed = false;
    if (op.extra.isEmpty && draft == op.text) _journal.setDraft(op.initial, '');
    _changed();
    bool posted = false;
    Future<void>? input;
    try {
      if (op.acceptedId == null) {
        await _prepareSubmission(page, op);
        if (_outgoing[op.initial] != op) return;
        await _journal.checkpoint(op.initial, op.toRow());
        if (_outgoing[op.initial] != op) return;
        posted = true;
        final result = await remote.post(
          op.endpoint!,
          op.body!,
          workspace: page.workspace,
        );
        if (result['success'] == false) {
          throw RemoteError(400, str(result['error'], str(result['message'])));
        }
        if (page.lane == Lane.asta) {
          op.acceptedId = page.id;
          if (_owns(page)) {
            final message = row(result['message']);
            final id = optional(message['id']);
            if (id != null && op.hasBubble) page.aliases[id] = op.bubble.id;
            _mergeAsta(page, {
              'messages': [message],
            });
          }
        } else if (op.endpoint!.endsWith('/runtime_guidance')) {
          op.acceptedId = page.id;
          final task = page.taskId;
          if (task != null && !_disposed) {
            final scope = op.initial;
            if (_followUps[scope]?.task != task) {
              _followUps[scope] = _FollowUps(task, page.committed);
            }
            _followUps[scope]!.pending.add(op.bubble);
          }
        } else {
          final data = row(result['data']);
          final cid = threadId(data['conversation_id']);
          final task = optional(data['task_id']);
          if (cid.isEmpty ||
              task == null ||
              page.id != null && cid != page.id ||
              page.workspace != null &&
                  data['workspace_id'] != page.workspace) {
            throw FormatException(
              local('提交回执无效', 'Invalid submission receipt'),
            );
          }
          op.acceptedId = cid;
          op.acceptedTask = task;
          if (_owns(page)) {
            page.title = str(data['conversation_title'], page.title);
            page.leaf = null;
            // Only inspect the input identity of a newly admitted task. On
            // resume/replay the bootstrap cursor is always authoritative.
            if (page.lane == Lane.agent &&
                result['replayed'] != true &&
                data['replayed'] != true) {
              input = _bindUser(page, op);
            }
          }
        }
        if (_outgoing[op.initial] != op) return;
        unawaited(_journal.checkpoint(op.initial, op.toRow()));
      }
      if (!_owns(page)) return;
      if (op.acceptedTask != null ||
          (op.acceptedId != null && page.id == null)) {
        page.id = op.acceptedId;
        page.taskId = op.acceptedTask;
        page.rebase = true;
        await _snapshot(page, input: input);
        if (!_owns(page)) return;
      }
      _completeSubmission(page, op);
      unawaited(refreshHistory());
      _planIndex(immediate: true);
    } catch (e) {
      if (_outgoing[op.initial] != op) return;
      _issue(page, e);
      op.failed = true;
      final rejection = e is RemoteError && e.status >= 400 && e.status < 500;
      op.retryable = !posted || op.acceptedId != null || op.safe || rejection;
      if (op.acceptedId != null) {
        // Preserve the exact accepted task while its snapshot is unavailable.
        page.rebase = true;
      } else if (!op.retryable) {
        page.error = local(
          '发送结果不确定，请先核对历史记录。不会自动重发。',
          'Delivery is uncertain. Check history before resending.',
        );
        await _reconcile(page, op);
      } else if (rejection) {
        unawaited(_journal.checkpoint(op.initial, null));
      }
    } finally {
      op.transmitting = false;
      if (_owns(page)) {
        _changed();
        _planPoll(page, now: true);
      } else if (!_disposed && _outgoing[op.initial] == op) {
        // A receipt cannot take over a different page. A reopened copy of the
        // same thread hydrates itself through its own bootstrap instead.
        final visible = _page;
        if (op.acceptedId != null) {
          _outgoing.remove(op.initial);
          unawaited(_journal.checkpoint(op.initial, null));
          if (visible.submission == op) visible.submission = null;
          if (visible.route == page.route && visible.id == op.acceptedId) {
            if (!visible.loading && !visible.refreshing) unawaited(refresh());
          } else if (visible.route == page.route) {
            unawaited(refreshHistory());
          }
          _planIndex(immediate: true);
        }
        _changed();
        _planPoll(visible);
      }
    }
  }

  void _completeSubmission(_View page, _Submission op) {
    if (!_owns(page) || page.submission != op) return;
    _outgoing.remove(op.initial);
    if (page.id != null && page.scope != op.initial) {
      final tail = _journal.draft(op.initial);
      if (tail.isNotEmpty && _journal.draft(page.scope).isEmpty) {
        _journal.setDraft(page.scope, tail);
        _journal.setDraft(op.initial, '');
      }
    }
    page.submission = null;
    page.error = null;
    _remember(page);
    unawaited(_journal.checkpoint(op.initial, null));
  }

  Future<void> _bindUser(_View page, _Submission op) async {
    try {
      final data = row(
        (await remote.get(
          '/api/tasks/${pathPart(op.acceptedTask!)}?from=0',
          workspace: page.workspace,
        ))['data'],
      );
      if (!_owns(page) ||
          data['task_id'] != op.acceptedTask ||
          data['workspace_id'] != page.workspace ||
          threadId(data['conversation_id']) != op.acceptedId) {
        return;
      }
      final event = rows(data['events'])
          .where(
            (e) =>
                e['type'] == 'user_message' &&
                row(e['data'])['is_task_input'] == true,
          )
          .firstOrNull;
      final id = optional(row(event?['data'])['message_id']);
      if (id != null) page.aliases[id] = op.bubble.id;
    } catch (_) {
      // Old hosts may not retain a completed task. Never resubmit the write.
    }
  }

  Future<void> _reconcile(_View page, _Submission op) async {
    if (!_owns(page)) return;
    try {
      if (page.lane == Lane.chat && page.id == null) {
        final latest = await remote.get('/api/chat/conversations');
        for (final item in rows(latest['data']).take(5)) {
          if (!_owns(page) || page.submission != op) return;
          final id = threadId(item['id']);
          if (id.isEmpty) continue;
          final view = row(
            (await remote.get(
              '/api/chat/conversations/${pathPart(id)}',
            ))['data'],
          );
          if (!_owns(page) || page.submission != op) return;
          final chat = row(row(row(view['document'])['metadata'])['chat']);
          if (chat['creation_operation_id'] != op.operation) continue;
          page.id = id;
          _apply(page, view, fresh: true);
          _completeSubmission(page, op);
          page.offline = false;
          _rememberThread(page);
          break;
        }
      } else if (page.id != null) {
        await _snapshot(page);
      }
      if (_owns(page)) {
        unawaited(refreshHistory());
        _changed();
        _planPoll(page);
      }
    } catch (_) {
      // Keep the original uncertain receipt until the user can reconcile it.
    }
  }

  void _recoverGuidance(_View page, Row queue) {
    if (page.taskId != null || page.id == null || page.savingRecovery) return;
    final pending = rows(queue['messages'])
        .where(
          (m) => optional(m['id']) != null && !page.recovered.contains(m['id']),
        )
        .toList();
    if (pending.isEmpty) return;
    page.savingRecovery = true;
    unawaited(_saveRecovery(page, pending));
  }

  Future<void> _saveRecovery(_View page, List<Row> pending) async {
    final path =
        '/api/input-draft?workspace_id=${pathPart(page.workspace!)}&conversation_id=${pathPart(page.id!)}';
    try {
      final draft = row(
        (await remote.get(path, workspace: page.workspace))['data'],
      );
      if (!_owns(page) || page.taskId != null) return;
      final recovered = strings(draft['recovered_ids']).toSet();
      final missing = pending
          .where((m) => recovered.add(str(m['id'])))
          .toList();
      if (missing.isEmpty) return;
      final content = [
        str(draft['content']),
        for (final m in missing) str(m['text']),
      ].where((s) => s.isNotEmpty).join('\n');
      final body = <String, dynamic>{
        ...draft,
        'content': content,
        'editor_json': null,
        'recovered_ids': recovered.toList(),
        'base_revision': number(draft['revision']),
        'sequence': 1,
        'client_id': uuid(),
      };
      for (final key in ['files', 'images', 'videos']) {
        final values = [...strings(draft[key])];
        for (final m in missing) {
          final items = m[key];
          if (items is List) {
            for (final item in items) {
              final file = optional(item) ?? optional(row(item)['path']);
              if (file == null) {
                throw FormatException(
                  local(
                    '附件已保留在电脑待恢复队列',
                    'Attachment preserved in the Host recovery queue.',
                  ),
                );
              }
              values.add(file);
            }
          }
        }
        body[key] = values;
      }
      await remote.post(path, body, workspace: page.workspace);
      if (!_owns(page)) return;
      page.recovered.addAll(recovered);
      if (_journal.draft(page.scope).isEmpty) {
        _journal.setDraft(page.scope, content);
      }
      page.activity = local(
        '未消费的引导已恢复到电脑草稿',
        'The unsent follow-up was recovered to the computer draft.',
      );
      _changed();
    } catch (e) {
      _issue(page, e);
      _changed();
    } finally {
      page.savingRecovery = false;
    }
  }
}
